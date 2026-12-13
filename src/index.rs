use crate::{storage, Result};
use mongodb::{bson::doc, IndexModel};
use std::collections::BTreeMap;

pub fn terms(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_lowercase)
}

pub fn run() -> Result<()> {
    let pages = storage::pages()?;
    pages.create_index(
        IndexModel::builder().keys(doc! {"postings.term":1}).build(),
        None,
    )?;
    crate::scale::documents(
        "index",
        &pages,
        doc! {"$expr":{"$ne":["$indexed","$revision"]}},
        |page| {
            let mut counts = BTreeMap::new();
            let mut length = 0_i64;
            for word in terms(page.get_str("title")?).chain(terms(page.get_str("text")?)) {
                *counts.entry(word).or_insert(0_i64) += 1;
                length += 1;
            }
            let postings = counts
                .into_iter()
                .map(|(term, tf)| doc! {"term":term,"tf":tf})
                .collect::<Vec<_>>();
            let revision = page.get_str("revision")?;
            pages.update_one(
                doc! {"_id":page.get_str("_id")?,"revision":revision},
                doc! {"$set":{"indexed":revision,"length":length,"postings":postings}},
                None,
            )?;
            Ok(())
        },
    )
}
