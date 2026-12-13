use crate::Result;
use mongodb::{
    bson::{doc, Document},
    options::UpdateOptions,
    sync::{Client, Collection},
};
use sha2::{Digest, Sha256};
use std::io::BufRead;

pub type Pages = Collection<Document>;

pub fn pages() -> Result<Pages> {
    let uri =
        std::env::var("CATCAT_MONGO_URL").unwrap_or_else(|_| "mongodb://127.0.0.1:27017".into());
    let db = std::env::var("CATCAT_DB").unwrap_or_else(|_| "catcat".into());
    Ok(Client::with_uri_str(uri)?.database(&db).collection("pages"))
}

pub fn run() -> Result<()> {
    let pages = pages()?;
    for line in std::io::stdin().lock().lines() {
        let page: Document = serde_json::from_str(&line?)?;
        save(&pages, page)?;
    }
    Ok(())
}

pub fn save(pages: &Pages, page: Document) -> Result<()> {
    let url = page.get_str("url")?;
    let title = page.get_str("title").unwrap_or_default();
    let text = page.get_str("text")?;
    let links = page.get_array("links")?;
    let hash = format!("{:x}", Sha256::digest(text.as_bytes()));
    let revision = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(title, text, links))?)
    );
    pages.update_one(doc!{"_id":url},doc!{
            "$set":{"title":title,"text":text,"links":links.clone(),"hash":hash,"revision":revision},
            "$currentDate":{"fetched":true}
        },UpdateOptions::builder().upsert(true).build())?;
    Ok(())
}
