//! Browser chrome data is not part of any WebView's origin storage.
use rusqlite::{Connection, Result};
use std::fmt::Write;
use url::Url;

pub(super) struct Profile {
    db: Connection,
    pub persistent: bool,
}

impl Profile {
    pub fn open() -> Result<Self> {
        let (db, persistent) = match Connection::open("browser.sqlite") {
            Ok(db) => (db, true),
            Err(_) => (Connection::open_in_memory()?, false),
        };
        db.execute_batch("CREATE TABLE IF NOT EXISTS bookmarks(url TEXT PRIMARY KEY);
                          CREATE TABLE IF NOT EXISTS history(url TEXT PRIMARY KEY);")?;
        Ok(Self { db, persistent })
    }

    pub fn record(&self, url: &Url, bookmark: bool) -> Result<()> {
        if !matches!(url.scheme(), "http" | "https") || url.as_str().len() > 2048 { return Ok(()); }
        let mut clean = url.clone();
        let _ = clean.set_password(None);
        let _ = clean.set_username("");
        if bookmark {
            self.db.execute("INSERT OR REPLACE INTO bookmarks VALUES (?1)", [clean.as_str()])?;
        } else {
            let tx = self.db.unchecked_transaction()?;
            tx.execute("INSERT OR REPLACE INTO history VALUES (?1)", [clean.as_str()])?;
            tx.execute("DELETE FROM history WHERE rowid NOT IN
                        (SELECT rowid FROM history ORDER BY rowid DESC LIMIT 96)", [])?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn list(&self, bookmarks: bool) -> Result<Url> {
        let (title, query) = if bookmarks { ("Bookmarks", "SELECT url FROM bookmarks ORDER BY rowid DESC") }
                             else { ("History", "SELECT url FROM history ORDER BY rowid DESC") };
        let mut html = format!("<!doctype html><meta charset=utf-8><title>{title}</title>\
            <style>body{{background:#121829;color:#f2f4ff;font:18px sans-serif;padding:24px}}\
            a{{color:#baaaff;overflow-wrap:anywhere}}</style><h1>{title}</h1>");
        if !self.persistent { html.push_str("<p>Session only: no writable profile disk.</p>"); }
        let mut query = self.db.prepare(query)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let text: String = row.get(0)?;
            if !Url::parse(&text).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) { continue; }
            let escaped = text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
            write!(html, "<p><a href=\"{escaped}\">{escaped}</a></p>").unwrap();
        }
        let encoded: String = url::form_urlencoded::byte_serialize(html.as_bytes()).collect();
        Ok(Url::parse(&format!("data:text/html;charset=utf-8,{}", encoded.replace('+', "%20"))).unwrap())
    }
}
