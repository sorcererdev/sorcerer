//! The changes a person makes to an aggregate's proposed tables: one line of text, a comma list
//! of `address=value` pairs, carried as any input's value is (`--set tables=…`, the form, the
//! record's `changes`).
//!
//! ```text
//! Workout.entries=workout_entries,Workout.entries.sets.weight=table
//! ```
//!
//! A value is a new name (snake_case) for the table or column at the address, or, at a
//! judgement point, `inline` or `table` (see `table_layout`).

use crate::domain::table_layout::Judgement;

/// The changes, in the order given, each address once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableChanges(Vec<Change>);

/// One change: the row's address, its new value, and where the change came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub address: String,
    pub value: String,
    pub origin: ChangeOrigin,
}

/// Whether a change was given now (the command line, the form) or read from the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeOrigin {
    Given,
    Record,
}

/// Why the changes' text cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesStop {
    /// A pair with no `=`, or nothing on one side of it.
    NotAPair { pair: String },
    /// One address changed twice.
    Twice { address: String },
    /// A value given one row that the line cannot hold: empty, or with a `,` or `=` in it.
    CannotWrite { value: String },
}

impl TableChanges {
    /// Reads the comma list. Spaces around a pair or its `=` are dropped; empty text is no
    /// change.
    ///
    /// Example: `"Workout.entries = workout_entries, Workout.entries.sets.weight=table"` is two
    /// changes; `"Workout.entries"` is refused as not a pair.
    pub fn read(text: &str) -> Result<TableChanges, ChangesStop> {
        let pairs: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|pair| !pair.is_empty())
            .collect();
        TableChanges::of_pairs(&pairs)
    }

    /// The changes of these `address=value` pairs (the record keeps them as a list).
    pub fn of_pairs(pairs: &[&str]) -> Result<TableChanges, ChangesStop> {
        let changes: Vec<Change> = pairs
            .iter()
            .map(|pair| change_of(pair))
            .collect::<Result<_, _>>()?;
        match changes.iter().enumerate().find(|(at, change)| {
            changes[..*at]
                .iter()
                .any(|before| before.address == change.address)
        }) {
            Some((_, twice)) => Err(ChangesStop::Twice {
                address: twice.address.clone(),
            }),
            None => Ok(TableChanges(changes)),
        }
    }

    /// The same changes, each marked as read from the record.
    pub fn from_the_record(self) -> TableChanges {
        TableChanges(
            self.0
                .into_iter()
                .map(|change| Change {
                    origin: ChangeOrigin::Record,
                    ..change
                })
                .collect(),
        )
    }

    /// These changes, then each of the record's whose address none of these has: what is given
    /// wins, address by address.
    ///
    /// Example: `Workout.entries=log` over the record's `Workout.entries=workout_entries` and
    /// `…weight=table` is `Workout.entries=log,…weight=table`.
    pub fn over(self, record: &TableChanges) -> TableChanges {
        let kept: Vec<Change> = record
            .0
            .iter()
            .filter(|change| self.at(&change.address).is_none())
            .cloned()
            .collect();
        TableChanges([self.0, kept].concat())
    }

    /// The changes as one line of text, the form `read` takes.
    pub fn written(&self) -> String {
        self.pairs().join(",")
    }

    /// Each change as `address=value`, in order.
    pub fn pairs(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|change| format!("{}={}", change.address, change.value))
            .collect()
    }

    /// Every change, in order.
    pub fn all(&self) -> &[Change] {
        &self.0
    }

    /// The change at this address, when there is one.
    pub fn at(&self, address: &str) -> Option<&Change> {
        self.0.iter().find(|change| change.address == address)
    }

    /// The judgement chosen at this address, when its change is `inline` or `table`.
    pub fn choice_at(&self, address: &str) -> Option<Judgement> {
        self.at(address)
            .and_then(|change| Judgement::named(&change.value))
    }

    /// These changes with the one at this address set to this value (trimmed): in its place
    /// when the address is changed already, else last. A value the line cannot hold, or an
    /// address it cannot, is refused.
    ///
    /// Example: `a=x,b=table` with `a` set to `y` is `a=y,b=table`; with `c` set to `inline`,
    /// `a=x,b=table,c=inline`; with `a` set to `x,y`, [`ChangesStop::CannotWrite`].
    pub fn with(&self, address: &str, value: &str) -> Result<TableChanges, ChangesStop> {
        let change = Change {
            address: address.trim().to_string(),
            value: value.trim().to_string(),
            origin: ChangeOrigin::Given,
        };
        let cannot_hold = |text: &str| text.is_empty() || text.contains([',', '=']);
        if cannot_hold(&change.address) || cannot_hold(&change.value) {
            return Err(ChangesStop::CannotWrite {
                value: value.to_string(),
            });
        }
        let changes = match self.at(&change.address) {
            Some(_) => self
                .0
                .iter()
                .map(|kept| match kept.address == change.address {
                    true => change.clone(),
                    false => kept.clone(),
                })
                .collect(),
            None => [self.0.clone(), vec![change]].concat(),
        };
        Ok(TableChanges(changes))
    }

    /// The same changes without the one at this address.
    pub fn without(&self, address: &str) -> TableChanges {
        TableChanges(
            self.0
                .iter()
                .filter(|change| change.address != address)
                .cloned()
                .collect(),
        )
    }

    /// The same changes without any given under this table's address: the table's own name
    /// (the address itself) and its columns' names (the address, `#`, the column).
    ///
    /// Example: `a#table=w,a#table#id=key,a=inline` without what is under `a#table` is `a=inline`.
    pub fn without_under(&self, table: &str) -> TableChanges {
        let column_prefix = format!("{table}#");
        TableChanges(
            self.0
                .iter()
                .filter(|change| {
                    change.address != table && !change.address.starts_with(&column_prefix)
                })
                .cloned()
                .collect(),
        )
    }

    /// Whether there are no changes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Change {
    /// Whether this change picks a judgement (`inline` or `table`) rather than giving a name.
    pub fn is_a_choice(&self) -> bool {
        Judgement::named(&self.value).is_some()
    }
}

fn change_of(pair: &str) -> Result<Change, ChangesStop> {
    let not_a_pair = || ChangesStop::NotAPair {
        pair: pair.to_string(),
    };
    let (address, value) = pair.split_once('=').ok_or_else(not_a_pair)?;
    let (address, value) = (address.trim(), value.trim());
    if address.is_empty() || value.is_empty() {
        return Err(not_a_pair());
    }
    Ok(Change {
        address: address.to_string(),
        value: value.to_string(),
        origin: ChangeOrigin::Given,
    })
}

/// The sentence for changes that cannot be read.
///
/// Example: "`Workout.entries`: write address=value, such as Workout.entries=workout_entries".
pub fn changes_stop_text(stop: &ChangesStop) -> String {
    match stop {
        ChangesStop::NotAPair { pair } => format!(
            "`{pair}`: write address=value, such as Workout.entries=workout_entries or \
             Workout.entries.sets.weight=table"
        ),
        ChangesStop::Twice { address } => {
            format!("{address} is changed twice: keep one change per row")
        }
        ChangesStop::CannotWrite { value } => {
            format!("\"{value}\" cannot be a name here: use letters, digits and _.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_set_again_keeps_its_place() {
        let changes = TableChanges::read("a=x,b=table").unwrap();
        assert_eq!(changes.with("a", "y").unwrap().written(), "a=y,b=table");
        assert_eq!(
            changes.with("c", " inline ").unwrap().written(),
            "a=x,b=table,c=inline"
        );
        for value in ["x,y", "x=y", " "] {
            assert_eq!(
                changes.with("a", value),
                Err(ChangesStop::CannotWrite {
                    value: value.into()
                })
            );
        }
    }

    #[test]
    fn without_under_drops_a_tables_name_and_its_columns_only() {
        let changes = TableChanges::read("a#table=w,a#table#id=key,a=inline,a.b=c").unwrap();
        assert_eq!(changes.without_under("a#table").written(), "a=inline,a.b=c");
    }

    #[test]
    fn pairs_read_and_write_back() {
        let changes = TableChanges::read(" a.b = c , d=table ").unwrap();
        assert_eq!(changes.written(), "a.b=c,d=table");
        assert_eq!(changes.choice_at("d"), Some(Judgement::Table));
        assert_eq!(changes.choice_at("a.b"), None);
        assert!(TableChanges::read("").unwrap().is_empty());
        assert_eq!(
            TableChanges::read("a"),
            Err(ChangesStop::NotAPair { pair: "a".into() })
        );
        assert_eq!(
            TableChanges::read("a=b,a=c"),
            Err(ChangesStop::Twice {
                address: "a".into()
            })
        );
    }
}
