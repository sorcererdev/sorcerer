//! The rules that lay an aggregate out as tables, before any name is changed (see
//! `table_layout` for what they give). Every choice a pack may make differently is read from
//! its `[tables]` conventions: the names, the kinds of the added columns, what an unreviewed
//! judgement takes, which tables carry the owner, a keyless child's key, and whether lists keep
//! their order.

use std::collections::BTreeMap;

use crate::domain::aggregate::{
    Aggregate, Held, ModelField, ModelForm, ModelType, Presence, Role, Stored, Target, TargetFound,
};
use crate::domain::file_shape::VariantData;
use crate::domain::model_conventions::{
    ChildKey, ListOrder, NameTemplate, OwnerOn, PresenceRule, TableConventions,
};
use crate::domain::table_changes::TableChanges;
use crate::domain::table_layout::{
    Column, ColumnRole, FieldSpot, Judgement, JudgementPoint, LaidTable, LayoutStop, OtherTables,
    RowStatus, Sharing, TableLayout, TableRef, judged_table_address,
};
use crate::domain::tables::Rows;

/// The aggregate's tables by rule, with the judgements the changes choose (the pack's default
/// for the others). Names are the conventions'; every status is `Rule`.
pub(crate) fn tables_by_rule(
    aggregate: &Aggregate,
    conventions: &TableConventions,
    kinds: &Rows,
    changes: &TableChanges,
    other: &OtherTables,
) -> Result<TableLayout, LayoutStop> {
    let rules = Rules {
        aggregate,
        conventions,
        kinds,
        changes,
        other,
    };
    let root = aggregate.root();
    let laid = rules.type_table(&TablePlace {
        model: root,
        table_address: root.name.clone(),
        address: root.name.clone(),
        held: Held::One,
        depth: 0,
        parent: None,
        held_as: HeldAs::root(),
    })?;
    Ok(TableLayout {
        root: aggregate.name.clone(),
        sharing: match aggregate.owner {
            Some(_) => Sharing::OnePersons,
            None => Sharing::Shared,
        },
        tables: laid.tables,
        judgements: laid.judgements,
        kind_words: kind_words(conventions, kinds),
        proposed: BTreeMap::new(),
        kind_order: aggregate.kind_order.clone(),
    })
}

/// Each kind's word on the screen: its `shown` cell, or the kind itself without `shown`.
fn kind_words(conventions: &TableConventions, kinds: &Rows) -> BTreeMap<String, String> {
    kinds
        .iter()
        .map(|(kind, cells)| {
            let shown = conventions
                .shown
                .as_ref()
                .and_then(|column| cells.get(column))
                .unwrap_or(kind);
            (kind.clone(), shown.clone())
        })
        .collect()
}

/// What the rules read: the model, the pack's conventions and kinds, the judgements chosen,
/// and the other aggregates' tables.
struct Rules<'r> {
    aggregate: &'r Aggregate,
    conventions: &'r TableConventions,
    kinds: &'r Rows,
    changes: &'r TableChanges,
    other: &'r OtherTables,
}

/// A type that gets a table of its own: where it is in the model, how it is held, and the
/// table it belongs to.
struct TablePlace<'p> {
    model: &'p ModelType,
    /// The table's own address, which a rename of the table names: the field path, or for a
    /// value a judgement gave a table, that path and `#table`.
    table_address: String,
    /// The field path the table's columns and the tables below it are addressed from.
    address: String,
    held: Held,
    depth: usize,
    parent: Option<HolderTable>,
    held_as: HeldAs,
}

/// The field of the parent table's type that a table holds: its path and its spot. Both are
/// empty for the root's table.
struct HeldAs {
    field: String,
    spot: FieldSpot,
}

impl HeldAs {
    fn root() -> HeldAs {
        HeldAs {
            field: String::new(),
            spot: FieldSpot::none(),
        }
    }
}

/// A table fields land in, as the tables below it need it.
#[derive(Clone)]
struct HolderTable {
    address: String,
    name: String,
    type_name: String,
    depth: usize,
}

/// Where fields are laid out: the table they land in, the address and field path before
/// their names, whether they may be empty as a whole, and the judgement point that inlined them.
#[derive(Clone)]
struct FieldsPlace {
    table: HolderTable,
    address: String,
    /// The path inside the table's type, ending in `.` (empty for the table's own type).
    field_path: String,
    presence: Presence,
    inlined_by: Option<String>,
    /// The enum variant the fields are in; empty when they are in none.
    variant: String,
}

/// Tables in order and the judgement points met.
#[derive(Default)]
struct Laid {
    tables: Vec<LaidTable>,
    judgements: Vec<JudgementPoint>,
}

/// Fields laid out: the columns they give their table, and what they lay out below it.
#[derive(Default)]
struct FieldsLaid {
    columns: Vec<Column>,
    below: Laid,
}

impl Laid {
    fn then(self, more: Laid) -> Laid {
        Laid {
            tables: [self.tables, more.tables].concat(),
            judgements: [self.judgements, more.judgements].concat(),
        }
    }
}

impl FieldsLaid {
    fn then(self, more: FieldsLaid) -> FieldsLaid {
        FieldsLaid {
            columns: [self.columns, more.columns].concat(),
            below: self.below.then(more.below),
        }
    }
}

impl FieldsPlace {
    /// The fields of a table's own type, addressed from the field path `address`.
    fn of_table(table: &HolderTable, address: &str) -> FieldsPlace {
        FieldsPlace {
            table: table.clone(),
            address: address.to_string(),
            field_path: String::new(),
            presence: Presence::Always,
            inlined_by: None,
            variant: String::new(),
        }
    }

    /// Whether these are the fields of the table's own type (not of an inlined value).
    fn is_the_tables_own_type(&self) -> bool {
        self.field_path.is_empty()
    }

    fn address_of(&self, field: &str) -> String {
        format!("{}.{field}", self.address)
    }

    fn path_of(&self, field: &str) -> String {
        format!("{}{field}", self.field_path)
    }

    /// The place of a value's fields, inlined at this field.
    fn inside(&self, field: &str, presence: Presence, point: &str) -> FieldsPlace {
        FieldsPlace {
            table: self.table.clone(),
            address: self.address_of(field),
            field_path: format!("{}.", self.path_of(field)),
            presence: either_optional(self.presence, presence),
            inlined_by: Some(point.to_string()),
            variant: String::new(),
        }
    }

    /// Where a field laid out here sits: in this place's inlined value and variant.
    fn spot_of(&self, field: &ModelField) -> FieldSpot {
        FieldSpot {
            inlined_by: self.inlined_by.clone(),
            variant: self.variant.clone(),
            part: field.name.clone(),
            presence: field.presence,
        }
    }

    /// What a table holding this field holds, as the table reads it.
    fn held_as(&self, field: &ModelField) -> HeldAs {
        HeldAs {
            field: self.path_of(&field.name),
            spot: self.spot_of(field),
        }
    }

    /// A field's column may be empty when the field or anything holding it may be.
    fn presence_of(&self, field: Presence) -> Presence {
        either_optional(self.presence, field)
    }
}

fn either_optional(first: Presence, second: Presence) -> Presence {
    match (first, second) {
        (Presence::Always, Presence::Always) => Presence::Always,
        _ => Presence::Optional,
    }
}

impl Rules<'_> {
    /// A type's table, then the tables below it: the key, the parent, the position, the owner,
    /// then the fields in written order.
    fn type_table(&self, place: &TablePlace<'_>) -> Result<Laid, LayoutStop> {
        let holder = HolderTable {
            address: place.table_address.clone(),
            name: self.named(&self.conventions.table, &[("name", &place.model.name)])?,
            type_name: place.model.name.clone(),
            depth: place.depth,
        };
        let added: Vec<Column> = [
            Some(self.key_column(place)?),
            self.parent_column(place)?,
            self.position_column(&place.address, place.held)?,
            self.owner_column(place)?,
        ]
        .into_iter()
        .flatten()
        .collect();
        let fields =
            self.own_fields(place.model, &FieldsPlace::of_table(&holder, &place.address))?;
        let table = LaidTable {
            name: holder.name.clone(),
            address: holder.address,
            type_name: holder.type_name,
            parent: self.parent_link(place),
            held: place.held,
            depth: place.depth,
            field: place.held_as.field.clone(),
            spot: place.held_as.spot.clone(),
            columns: [added, fields.columns].concat(),
            status: RowStatus::Rule,
        };
        Ok(Laid {
            tables: vec![table],
            judgements: Vec::new(),
        }
        .then(fields.below))
    }

    /// A struct's fields, or an enum's tag and its variants' fields.
    fn own_fields(&self, model: &ModelType, place: &FieldsPlace) -> Result<FieldsLaid, LayoutStop> {
        match &model.form {
            ModelForm::Struct => self.fields(&model.fields, place),
            ModelForm::Enum(_) => {
                let tag = self.named(&self.conventions.tag, &[("field", &model.name)])?;
                self.enum_columns(model, place, &tag, &|part| Ok(part.to_string()))
            }
        }
    }

    /// The key: the type's own id field, or the pack's key for a type with none.
    fn key_column(&self, place: &TablePlace<'_>) -> Result<Column, LayoutStop> {
        let own = place
            .model
            .fields
            .iter()
            .find(|field| field.role == Role::Id);
        let (role, field, spot) = match (own, self.conventions.child_key) {
            (Some(own), _) => (
                ColumnRole::Id,
                own.name.clone(),
                FieldSpot {
                    part: own.name.clone(),
                    presence: own.presence,
                    ..FieldSpot::none()
                },
            ),
            (None, ChildKey::Surrogate) => {
                (ColumnRole::Surrogate, String::new(), FieldSpot::none())
            }
        };
        Ok(Column {
            field,
            spot,
            ..self.added_column(
                &place.address,
                "id",
                self.named(&self.conventions.id, &[])?,
                &self.conventions.kinds.id,
                role,
            )
        })
    }

    fn parent_column(&self, place: &TablePlace<'_>) -> Result<Option<Column>, LayoutStop> {
        let Some(parent) = &place.parent else {
            return Ok(None);
        };
        let name = self.named(&self.conventions.parent, &[("parent", &parent.type_name)])?;
        Ok(Some(Column {
            target: Some(TableRef::Here {
                address: parent.address.clone(),
                name: parent.name.clone(),
            }),
            ..self.added_column(
                &place.address,
                "parent",
                name,
                &self.conventions.kinds.id,
                ColumnRole::Parent,
            )
        }))
    }

    fn parent_link(&self, place: &TablePlace<'_>) -> Option<TableRef> {
        place.parent.as_ref().map(|parent| TableRef::Here {
            address: parent.address.clone(),
            name: parent.name.clone(),
        })
    }

    /// The position of a row in its list, when the pack keeps lists in order.
    fn position_column(&self, address: &str, held: Held) -> Result<Option<Column>, LayoutStop> {
        match (held, self.conventions.ordered_lists) {
            (Held::Many, ListOrder::ByPosition) => Ok(Some(self.added_column(
                address,
                "position",
                self.named(&self.conventions.position, &[])?,
                &self.conventions.kinds.position,
                ColumnRole::Position,
            ))),
            _ => Ok(None),
        }
    }

    /// The owner column, on the root's table, or on every table when the pack says so.
    fn owner_column(&self, place: &TablePlace<'_>) -> Result<Option<Column>, LayoutStop> {
        let Some(owner) = &self.aggregate.owner else {
            return Ok(None);
        };
        if place.depth > 0 && self.conventions.owner_on == OwnerOn::Root {
            return Ok(None);
        }
        let kind = &self.conventions.kinds.owner;
        let name = self.column_name(&owner.field, kind)?;
        let field = match place.depth {
            0 => owner.field.clone(),
            _ => String::new(),
        };
        Ok(Some(Column {
            spot: FieldSpot {
                part: field.clone(),
                ..FieldSpot::none()
            },
            field,
            refers_to: owner.refers_to.clone(),
            target_key: self.root_key_of(&owner.refers_to, None)?,
            target: Some(TableRef::Elsewhere {
                name: self.root_table_of(&owner.refers_to, None)?,
            }),
            ..self.added_column(&place.address, "owner", name, kind, ColumnRole::Owner)
        }))
    }

    /// A column the rules add, at `<table>#<what>`.
    fn added_column(
        &self,
        table: &str,
        what: &str,
        name: String,
        kind: &str,
        role: ColumnRole,
    ) -> Column {
        Column {
            name,
            address: format!("{table}#{what}"),
            kind: kind.to_string(),
            presence: Presence::Always,
            role,
            field: String::new(),
            target: None,
            core: String::new(),
            refers_to: String::new(),
            target_key: String::new(),
            spot: FieldSpot::none(),
            status: RowStatus::Rule,
        }
    }

    /// Each field in written order. The table's own id and the root's owner are already its
    /// key and owner column. Every field is tried, so the fields the model did not understand
    /// are all named in one stop.
    fn fields(&self, fields: &[ModelField], place: &FieldsPlace) -> Result<FieldsLaid, LayoutStop> {
        fields
            .iter()
            .filter(|field| !self.is_already_a_column(field, place))
            .map(|field| self.field(field, place))
            .reduce(both_laid_or_all_stops)
            .unwrap_or_else(|| Ok(FieldsLaid::default()))
    }

    fn is_already_a_column(&self, field: &ModelField, place: &FieldsPlace) -> bool {
        let own_type = place.is_the_tables_own_type();
        match field.role {
            Role::Id => own_type,
            Role::Owner => own_type && place.table.depth == 0,
            _ => false,
        }
    }

    /// One field by its role and how it is held.
    fn field(&self, field: &ModelField, place: &FieldsPlace) -> Result<FieldsLaid, LayoutStop> {
        let address = place.address_of(&field.name);
        match (field.role, field.held) {
            (Role::Value, Held::One) => Ok(self.column_only(self.value_column(field, place)?)),
            (Role::Value, Held::Many) => {
                self.plain_list(field, place, &field.kind, ColumnRole::Value)
            }
            (Role::Reference, _) => Ok(self.column_only(self.reference_column(field, place)?)),
            (Role::Owner, _) => Ok(self.column_only(self.owner_reference(field, place)?)),
            (Role::Owned, _) => self.owned(field, place),
            (Role::Id, _) => Err(LayoutStop::NotLaidOut {
                address,
                why: own_id_inlined_text(&place.table.type_name),
            }),
            // A field is never a position (only a parameter is); read so, it is not understood.
            (Role::Unknown | Role::Position, _) => {
                Err(LayoutStop::not_understood(address, self.problem_of(field)))
            }
        }
    }

    fn column_only(&self, column: Column) -> FieldsLaid {
        FieldsLaid {
            columns: vec![column],
            below: Laid::default(),
        }
    }

    /// A column of a field, named by `column` with its kind's suffix.
    fn field_column(
        &self,
        field: &ModelField,
        place: &FieldsPlace,
        kind: &str,
        role: ColumnRole,
    ) -> Result<Column, LayoutStop> {
        Ok(Column {
            name: self.column_name(&field.name, kind)?,
            address: place.address_of(&field.name),
            kind: kind.to_string(),
            presence: place.presence_of(field.presence),
            role,
            field: place.path_of(&field.name),
            target: None,
            core: field.type_text.core.clone(),
            refers_to: String::new(),
            target_key: String::new(),
            spot: place.spot_of(field),
            status: RowStatus::Rule,
        })
    }

    fn value_column(&self, field: &ModelField, place: &FieldsPlace) -> Result<Column, LayoutStop> {
        self.field_column(field, place, &field.kind, ColumnRole::Value)
    }

    /// A reference to another root, pointing at its table: from its record, else by the
    /// `table` convention. A root with no repository yet, or none written, stops.
    fn reference_column(
        &self,
        field: &ModelField,
        place: &FieldsPlace,
    ) -> Result<Column, LayoutStop> {
        let address = place.address_of(&field.name);
        let target = self.reference_target(field, &address)?;
        let (refers_to, feature) = match &field.target {
            Some(Target {
                name,
                found: TargetFound::In(feature),
                ..
            }) => (name.clone(), Some(feature.as_str())),
            Some(Target { name, .. }) => (name.clone(), None),
            None => (String::new(), None),
        };
        Ok(Column {
            target: Some(target),
            target_key: self.root_key_of(&refers_to, feature)?,
            refers_to,
            ..self.field_column(
                field,
                place,
                &self.conventions.kinds.id,
                ColumnRole::Reference,
            )?
        })
    }

    fn reference_target(&self, field: &ModelField, address: &str) -> Result<TableRef, LayoutStop> {
        let Some(target) = &field.target else {
            return Err(LayoutStop::not_understood(
                address.to_string(),
                self.problem_of(field),
            ));
        };
        let stop_with = |stop: fn(String, String) -> LayoutStop| {
            Err(stop(address.to_string(), target.name.clone()))
        };
        if target.name == self.aggregate.name {
            let root = self.aggregate.root();
            return Ok(TableRef::Here {
                address: root.name.clone(),
                name: self.named(&self.conventions.table, &[("name", &root.name)])?,
            });
        }
        if self
            .aggregate
            .types
            .iter()
            .any(|found| found.name == target.name)
        {
            return Err(LayoutStop::NotLaidOut {
                address: address.to_string(),
                why: inner_reference_text(&target.name),
            });
        }
        match (&target.found, target.stored) {
            (TargetFound::NotWritten, _) => {
                stop_with(|address, target| LayoutStop::NotWritten { address, target })
            }
            (TargetFound::InSeveral(_), _) => Err(LayoutStop::not_understood(
                address.to_string(),
                self.problem_of(field),
            )),
            (TargetFound::In(_), Stored::NotYet) => {
                stop_with(|address, target| LayoutStop::NotStored { address, target })
            }
            (TargetFound::In(feature), Stored::Yes) => Ok(TableRef::Elsewhere {
                name: self.root_table_of(&target.name, Some(feature))?,
            }),
        }
    }

    /// A field of the owner's type below the root: a reference to the owner's table.
    fn owner_reference(
        &self,
        field: &ModelField,
        place: &FieldsPlace,
    ) -> Result<Column, LayoutStop> {
        let Some(owner) = &self.aggregate.owner else {
            return Err(LayoutStop::not_understood(
                place.address_of(&field.name),
                self.problem_of(field),
            ));
        };
        let kind = &self.conventions.kinds.owner;
        Ok(Column {
            refers_to: owner.refers_to.clone(),
            target_key: self.root_key_of(&owner.refers_to, None)?,
            target: Some(TableRef::Elsewhere {
                name: self.root_table_of(&owner.refers_to, None)?,
            }),
            ..self.field_column(field, place, kind, ColumnRole::Reference)?
        })
    }

    /// The table of another root (in this feature, when the reference says): its record's,
    /// else the `table` convention's.
    fn root_table_of(&self, root: &str, feature: Option<&str>) -> Result<String, LayoutStop> {
        match self.other.root_table_of(root, feature) {
            Some(table) => Ok(table.to_string()),
            None => self.named(&self.conventions.table, &[("name", root)]),
        }
    }

    /// The key column of another root's table: its record's, else the `id` convention's.
    fn root_key_of(&self, root: &str, feature: Option<&str>) -> Result<String, LayoutStop> {
        match self.other.root_key_of(root, feature) {
            Some(key) => Ok(key.to_string()),
            None => self.named(&self.conventions.id, &[]),
        }
    }

    /// An owned type: a simple enum is a column (or a list of them a child table), a list of
    /// structs a child table, and a single value or an enum with data a judgement point.
    fn owned(&self, field: &ModelField, place: &FieldsPlace) -> Result<FieldsLaid, LayoutStop> {
        let address = place.address_of(&field.name);
        let Some(model) = self.type_named(&field.type_text.core) else {
            return Err(LayoutStop::NotLaidOut {
                address,
                why: unreached_type_text(&field.type_text.core),
            });
        };
        let simple_enum =
            matches!(model.form, ModelForm::Enum(_)) && !model.form.is_enum_with_data();
        let variant_kind = &self.conventions.kinds.variant;
        match (simple_enum, &model.form, field.held) {
            (true, _, Held::One) => Ok(self.column_only(self.field_column(
                field,
                place,
                variant_kind,
                ColumnRole::Variant,
            )?)),
            (true, _, Held::Many) => {
                self.plain_list(field, place, variant_kind, ColumnRole::Variant)
            }
            (false, ModelForm::Enum(_), Held::Many) => Err(LayoutStop::NotLaidOut {
                address,
                why: list_of_enums_text(&model.name),
            }),
            (false, ModelForm::Struct, Held::Many) => {
                let laid = self.type_table(&TablePlace {
                    model,
                    table_address: address.clone(),
                    address,
                    held: Held::Many,
                    depth: place.table.depth + 1,
                    parent: Some(place.table.clone()),
                    held_as: place.held_as(field),
                })?;
                Ok(FieldsLaid {
                    columns: Vec::new(),
                    below: laid,
                })
            }
            (false, _, Held::One) => self.judgement(field, model, place),
        }
    }

    fn type_named(&self, name: &str) -> Option<&ModelType> {
        self.aggregate.types.iter().find(|found| found.name == name)
    }

    /// A list of plain values (or of a simple enum's variants): a child table of one column.
    fn plain_list(
        &self,
        field: &ModelField,
        place: &FieldsPlace,
        kind: &str,
        role: ColumnRole,
    ) -> Result<FieldsLaid, LayoutStop> {
        let address = place.address_of(&field.name);
        let holder = &place.table;
        let name = self.named(
            &self.conventions.list,
            &[("parent", &holder.type_name), ("field", &field.name)],
        )?;
        let parent_name = self.named(&self.conventions.parent, &[("parent", &holder.type_name)])?;
        let parent = TableRef::Here {
            address: holder.address.clone(),
            name: holder.name.clone(),
        };
        let key = match self.conventions.child_key {
            ChildKey::Surrogate => ColumnRole::Surrogate,
        };
        let columns: Vec<Column> = [
            Some(self.added_column(
                &address,
                "id",
                self.named(&self.conventions.id, &[])?,
                &self.conventions.kinds.id,
                key,
            )),
            Some(Column {
                target: Some(parent.clone()),
                ..self.added_column(
                    &address,
                    "parent",
                    parent_name,
                    &self.conventions.kinds.id,
                    ColumnRole::Parent,
                )
            }),
            self.position_column(&address, Held::Many)?,
            Some(Column {
                core: field.type_text.core.clone(),
                ..self.added_column(
                    &address,
                    "value",
                    self.named(&self.conventions.value, &[])?,
                    kind,
                    role,
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let table = LaidTable {
            name,
            address,
            type_name: String::new(),
            parent: Some(parent),
            held: Held::Many,
            depth: holder.depth + 1,
            field: place.path_of(&field.name),
            spot: place.spot_of(field),
            columns,
            status: RowStatus::Rule,
        };
        Ok(FieldsLaid {
            columns: Vec::new(),
            below: Laid {
                tables: vec![table],
                judgements: Vec::new(),
            },
        })
    }

    /// A single owned value or an enum with data: inline columns or a table of its own, as
    /// the change chooses, else as the pack's `judgement` says.
    fn judgement(
        &self,
        field: &ModelField,
        model: &ModelType,
        place: &FieldsPlace,
    ) -> Result<FieldsLaid, LayoutStop> {
        let address = place.address_of(&field.name);
        let choice = self
            .changes
            .choice_at(&address)
            .unwrap_or(self.conventions.judgement);
        let point = JudgementPoint {
            address: address.clone(),
            field: place.path_of(&field.name),
            type_name: model.name.clone(),
            spot: place.spot_of(field),
            columns_presence: place.presence_of(field.presence),
            holder: place.table.address.clone(),
            choice,
            status: RowStatus::Rule,
        };
        let laid = match choice {
            Judgement::Inline => self.inlined(field, model, place, &address)?,
            Judgement::Table => FieldsLaid {
                columns: Vec::new(),
                below: self.type_table(&TablePlace {
                    model,
                    table_address: judged_table_address(&address),
                    address,
                    held: Held::One,
                    depth: place.table.depth + 1,
                    parent: Some(place.table.clone()),
                    held_as: place.held_as(field),
                })?,
            },
        };
        let first = Laid {
            tables: Vec::new(),
            judgements: vec![point],
        };
        Ok(FieldsLaid {
            columns: laid.columns,
            below: first.then(laid.below),
        })
    }

    /// A value's columns in its holder's table, each named by `inline` from the field and the
    /// name it would have in a table of its own; an optional struct's first column says
    /// whether it is there, when the pack names one.
    fn inlined(
        &self,
        field: &ModelField,
        model: &ModelType,
        place: &FieldsPlace,
        point: &str,
    ) -> Result<FieldsLaid, LayoutStop> {
        let inside = place.inside(&field.name, field.presence, point);
        let part_name = |part: &str| {
            self.named(
                &self.conventions.inline,
                &[("field", &field.name), ("part", part)],
            )
        };
        match &model.form {
            ModelForm::Struct => {
                let laid = self.fields(&model.fields, &inside)?;
                let columns = laid
                    .columns
                    .into_iter()
                    .map(|column| {
                        Ok(Column {
                            name: part_name(&column.name)?,
                            ..column
                        })
                    })
                    .collect::<Result<Vec<Column>, LayoutStop>>()?;
                let presence = self.presence_column(field, place, point)?;
                Ok(FieldsLaid {
                    columns: [presence.into_iter().collect(), columns].concat(),
                    below: laid.below,
                })
            }
            ModelForm::Enum(_) => {
                let tag = self.named(&self.conventions.tag, &[("field", &field.name)])?;
                self.enum_columns(model, &inside, &tag, &part_name)
            }
        }
    }

    /// The column saying an optional value kept inline is there, at `<value>#presence`: none
    /// for a value always there or when the pack has no `present` rule. It may be empty only
    /// when what holds the value may be absent.
    fn presence_column(
        &self,
        field: &ModelField,
        place: &FieldsPlace,
        point: &str,
    ) -> Result<Option<Column>, LayoutStop> {
        let (Presence::Optional, Some(PresenceRule { name, kind })) =
            (field.presence, &self.conventions.present)
        else {
            return Ok(None);
        };
        Ok(Some(Column {
            presence: place.presence,
            field: place.path_of(&field.name),
            spot: FieldSpot {
                inlined_by: Some(point.to_string()),
                ..FieldSpot::none()
            },
            ..self.added_column(
                point,
                "presence",
                self.named(name, &[("field", &field.name)])?,
                kind,
                ColumnRole::Presence,
            )
        }))
    }

    /// An enum with data as columns: the tag naming the variant, then each variant's fields,
    /// every one of them nullable, a part named `<variant>_<column>` and then by `part_name`.
    fn enum_columns(
        &self,
        model: &ModelType,
        place: &FieldsPlace,
        tag: &str,
        part_name: &dyn Fn(&str) -> Result<String, LayoutStop>,
    ) -> Result<FieldsLaid, LayoutStop> {
        let ModelForm::Enum(variants) = &model.form else {
            return Ok(FieldsLaid::default());
        };
        let tag_field = place.field_path.trim_end_matches('.').to_string();
        let tag_column = Column {
            name: tag.to_string(),
            address: format!("{}#tag", place.address),
            kind: self.conventions.kinds.variant.clone(),
            presence: place.presence,
            role: ColumnRole::Tag,
            field: tag_field,
            target: None,
            core: String::new(),
            refers_to: String::new(),
            target_key: String::new(),
            spot: FieldSpot {
                inlined_by: place.inlined_by.clone(),
                ..FieldSpot::none()
            },
            status: RowStatus::Rule,
        };
        let mut with_data = variants
            .iter()
            .filter(|variant| variant.data == VariantData::Fields);
        with_data.try_fold(self.column_only(tag_column), |laid, variant| {
            let inside = FieldsPlace {
                address: place.address_of(&variant.name),
                field_path: format!("{}.", place.path_of(&variant.name)),
                presence: Presence::Optional,
                variant: variant.name.clone(),
                ..place.clone()
            };
            let fields = self.fields(&variant.fields, &inside)?;
            let columns = fields
                .columns
                .into_iter()
                .map(|column| {
                    let part = self.named(
                        &self.conventions.variant,
                        &[("variant", &variant.name), ("part", &column.name)],
                    )?;
                    Ok(Column {
                        name: part_name(&part)?,
                        ..column
                    })
                })
                .collect::<Result<_, LayoutStop>>()?;
            Ok(laid.then(FieldsLaid {
                columns,
                below: fields.below,
            }))
        })
    }

    /// A field's column name: `column` over the field and its kind's suffix.
    fn column_name(&self, field: &str, kind: &str) -> Result<String, LayoutStop> {
        let suffix = self
            .conventions
            .suffix_column
            .as_ref()
            .and_then(|column| self.kinds.get(kind)?.get(column))
            .map_or("", String::as_str);
        self.named(
            &self.conventions.column,
            &[("field", field), ("suffix", suffix)],
        )
    }

    fn named(
        &self,
        template: &NameTemplate,
        values: &[(&str, &str)],
    ) -> Result<String, LayoutStop> {
        template
            .written(values)
            .map_err(|why| LayoutStop::Convention { why })
    }

    /// The model's sentence for a field it did not understand.
    fn problem_of(&self, field: &ModelField) -> String {
        let named = |problem: &&crate::domain::aggregate::ModelProblem| {
            problem.field == field.name || problem.field.ends_with(&format!(".{}", field.name))
        };
        self.aggregate.problems.iter().find(named).map_or_else(
            || format!("{} is not understood", field.type_text.written),
            |problem| problem.why.clone(),
        )
    }
}

/// Two fields' results as one: both laid out, or the stop, which names the fields the model did
/// not understand from both.
fn both_laid_or_all_stops(
    earlier: Result<FieldsLaid, LayoutStop>,
    later: Result<FieldsLaid, LayoutStop>,
) -> Result<FieldsLaid, LayoutStop> {
    match (earlier, later) {
        (Ok(laid), Ok(more)) => Ok(laid.then(more)),
        (Ok(_), Err(stop)) | (Err(stop), Ok(_)) => Err(stop),
        (Err(first), Err(second)) => Err(first.and_also(second)),
    }
}

fn own_id_inlined_text(holder: &str) -> String {
    format!("a value with its own id is not inlined into {holder}: give it its own table (=table)")
}

fn inner_reference_text(target: &str) -> String {
    format!("a reference to {target}, inside this aggregate, is not laid out yet")
}

/// The model walk reaches every owned type, an enum's variants' fields included, so this is
/// said only of a type the walk left out for another reason (one that holds its own holder).
fn unreached_type_text(core: &str) -> String {
    format!("{core} is not among the types the model reached from the root, so it is not laid out")
}

fn list_of_enums_text(name: &str) -> String {
    format!("a list of {name}, an enum with data, is not laid out yet: hold a struct holding it")
}
