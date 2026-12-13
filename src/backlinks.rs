use crate::{storage, Result};
use mongodb::{bson::doc, IndexModel};
use std::collections::BTreeSet;

pub fn run() -> Result<()> {
    let pages = storage::pages()?;
    pages.create_index(IndexModel::builder().keys(doc! {"targets":1}).build(), None)?;
    crate::scale::documents(
        "backlinks",
        &pages,
        doc! {"$expr":{"$ne":["$linked","$revision"]}},
        |page| {
            let source = page.get_str("_id")?;
            let targets = page
                .get_array("links")?
                .iter()
                .filter_map(|link| link.as_str())
                .filter(|url| *url != source)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            let revision = page.get_str("revision")?;
            pages.update_one(
                doc! {"_id":source,"revision":revision},
                doc! {"$set":{"linked":revision,"targets":targets}},
                None,
            )?;
            Ok(())
        },
    )
}
