//! Append-only file repository. Each save appends one line; loading replays the
//! log, and the last record for an id wins. Std only; the format is
//! `id|status|SKU*qty,SKU*qty`.

use crate::application::{OrderRepository, StorageError};
use crate::domain::{Order, OrderId, Quantity, Sku, Status};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

/// A log file plus an in-memory index rebuilt at open.
#[derive(Debug)]
pub struct FileRepo {
    path: PathBuf,
    index: BTreeMap<OrderId, Order>,
}

fn storage(e: impl std::error::Error + Send + Sync + 'static) -> StorageError {
    StorageError(Box::new(e))
}

#[derive(Debug, thiserror::Error)]
#[error("corrupt record on line {line}")]
struct Corrupt {
    line: usize,
}

impl FileRepo {
    /// Opens (or creates) the log and replays it.
    ///
    /// # Errors
    /// I/O failure or a corrupt record.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let path = path.into();
        let mut index = BTreeMap::new();
        match File::open(&path) {
            Ok(f) => {
                for (i, line) in BufReader::new(f).lines().enumerate() {
                    let line = line.map_err(storage)?;
                    let order = decode(&line).ok_or_else(|| storage(Corrupt { line: i + 1 }))?;
                    index.insert(order.id, order);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(storage(e)),
        }
        Ok(Self { path, index })
    }
}

fn encode(o: &Order) -> String {
    let status = match o.status() {
        Status::Placed => "P",
        Status::Shipped => "S",
        Status::Cancelled => "C",
    };
    let lines: Vec<String> = o
        .lines()
        .iter()
        .map(|(s, q)| format!("{}*{}", s.as_str(), q.get()))
        .collect();
    format!("{}|{status}|{}", o.id.0, lines.join(","))
}

fn decode(line: &str) -> Option<Order> {
    let mut parts = line.splitn(3, '|');
    let id = OrderId(parts.next()?.parse().ok()?);
    let status = match parts.next()? {
        "P" => Status::Placed,
        "S" => Status::Shipped,
        "C" => Status::Cancelled,
        _ => return None,
    };
    let lines = parts
        .next()?
        .split(',')
        .map(|item| {
            let (s, q) = item.split_once('*')?;
            Some((Sku::parse(s).ok()?, Quantity::new(q.parse().ok()?).ok()?))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Order::restore(id, lines, status))
}

impl OrderRepository for FileRepo {
    fn next_id(&mut self) -> Result<OrderId, StorageError> {
        Ok(OrderId(
            self.index.keys().next_back().map_or(1, |id| id.0 + 1),
        ))
    }

    fn save(&mut self, order: &Order) -> Result<(), StorageError> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(storage)?;
        writeln!(f, "{}", encode(order)).map_err(storage)?;
        f.sync_data().map_err(storage)?; // durable before we report success
        self.index.insert(order.id, order.clone());
        Ok(())
    }

    fn get(&self, id: OrderId) -> Result<Option<Order>, StorageError> {
        Ok(self.index.get(&id).cloned())
    }
}
