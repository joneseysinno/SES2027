//! Contacts (stored in the shared `client` space): list, add, edit, remove,
//! bulk import, and the next project code for a client code.

use super::store::{self, Stored};
use std::collections::HashMap;

use ses_ports::{NodeRef, Op, Tag, Principal, SesError, SesResult, now_ms, spaces};

use crate::contacts::{self, ContactFields};
use crate::dto::*;

use super::service::{ClientRec, ProjectRec, ProjectService};

/// Puts per graph write during an import, so one huge sheet does not become
/// one huge transaction.
const IMPORT_CHUNK: usize = 100;
/// Rows accepted in one import request.
const IMPORT_MAX_ROWS: usize = 5000;

fn can_edit(p: &Principal) -> bool {
    p.can_create_projects() || p.can_view_billing()
}

fn forbid_edit(p: &Principal) -> SesResult<()> {
    if can_edit(p) {
        Ok(())
    } else {
        Err(SesError::Forbidden("You cannot change contacts".into()))
    }
}

/// Tidy and check a contact typed into a form.
fn prepare(new: &ContactFields) -> SesResult<ContactFields> {
    let tidied = contacts::tidy(new).fields;
    contacts::validate(&tidied).map_err(SesError::Invalid)?;
    Ok(tidied)
}

impl ProjectService {
    /// Candidates that share a name key or email with `info`, for duplicate checks.
    fn matching_contact(
        &self,
        info: &ContactFields,
        except: Option<NodeRef>,
    ) -> SesResult<Option<ClientRec>> {
        let mut ids = Vec::new();
        let key = contacts::name_key(&info.name);
        if !key.is_empty() {
            ids.extend(
                self.graph
                    .find_tag(spaces::CLIENT, Tag::text(store::tag::NAME_KEY, &key))?,
            );
        }
        if !info.email.trim().is_empty() {
            for id in self
                .graph
                .find_tag(spaces::CLIENT, Tag::text(store::tag::EMAIL, &info.email))?
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        for id in ids {
            if except == Some(id) {
                continue;
            }
            if let Some(c) = ClientRec::read(self.graph.as_ref(), id)?
                && contacts::same_contact(&c.info, info).is_some()
            {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    fn project_counts(&self) -> SesResult<HashMap<NodeRef, usize>> {
        let mut counts = HashMap::new();
        for (_, p) in ProjectRec::list(self.graph.as_ref())? {
            *counts.entry(p.client).or_insert(0) += 1;
        }
        Ok(counts)
    }

    fn client_dto(id: NodeRef, rec: ClientRec, projects: usize) -> ClientDto {
        ClientDto {
            id,
            info: rec.info,
            projects,
            version: 0,
        }
    }

    /// Everyone signed in may read contacts: a project page shows its client.
    pub fn list_clients(&self, _p: &Principal) -> SesResult<Vec<ClientDto>> {
        let counts = self.project_counts()?;
        let mut out: Vec<ClientDto> = ClientRec::list(self.graph.as_ref())?
            .into_iter()
            .map(|(id, c)| {
                let n = counts.get(&id).copied().unwrap_or(0);
                Self::client_dto(id, c, n)
            })
            .collect();
        out.sort_by(|a, b| {
            (
                a.info.name.to_lowercase(),
                a.info.contact_person.to_lowercase(),
            )
                .cmp(&(
                    b.info.name.to_lowercase(),
                    b.info.contact_person.to_lowercase(),
                ))
        });
        Ok(out)
    }

    pub fn get_client(&self, _p: &Principal, id: NodeRef) -> SesResult<ClientDto> {
        let rec: ClientRec = self.load(id, spaces::CLIENT, "contact")?;
        let n = self.project_counts()?.get(&id).copied().unwrap_or(0);
        let mut dto = Self::client_dto(id, rec, n);
        dto.version = self.graph.version(&id)?;
        Ok(dto)
    }

    pub fn create_client(&self, p: &Principal, new: NewClient) -> SesResult<ClientDto> {
        forbid_edit(p)?;
        let info = prepare(&new)?;
        let _lock = self.graph.command();
        if let Some(c) = self.matching_contact(&info, None)? {
            return Err(SesError::Conflict(format!(
                "{} is already a contact",
                c.info.name
            )));
        }
        let now = now_ms();
        let name_key = contacts::name_key(&info.name);
        let rec = ClientRec {
            info,
            name_key,
            created_at: now,
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::CLIENT)?;
        self.graph.apply(vec![rec.body_op(id)?])?;
        let mut dto = Self::client_dto(id, rec, 0);
        dto.version = self.graph.version(&id)?;
        Ok(dto)
    }

    pub fn update_client(
        &self,
        p: &Principal,
        id: NodeRef,
        new: NewClient,
    ) -> SesResult<ClientDto> {
        self.update_client_at(p, id, new, ses_ports::ExpectVersion::default())
    }

    /// [`Self::update_client`], refused with 409 when the contact is no
    /// longer at the version the caller loaded.
    pub fn update_client_at(
        &self,
        p: &Principal,
        id: NodeRef,
        new: NewClient,
        expect: ses_ports::ExpectVersion,
    ) -> SesResult<ClientDto> {
        forbid_edit(p)?;
        let info = prepare(&new)?;
        let _lock = self.graph.command();
        let mut rec: ClientRec = self.load(id, spaces::CLIENT, "contact")?;
        if let Some(c) = self.matching_contact(&info, Some(id))?.filter(|c| {
            contacts::same_contact(&c.info, &info) == Some(MatchReason::SameName)
                && contacts::name_key(&c.info.contact_person)
                    == contacts::name_key(&info.contact_person)
        }) {
            return Err(SesError::Conflict(format!(
                "Another contact is already called {}",
                c.info.name
            )));
        }
        rec.name_key = contacts::name_key(&info.name);
        rec.info = info;
        rec.updated_at = now_ms();
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        ops.push(rec.body_op(id)?);
        self.graph.apply(ops)?;
        let n = self.project_counts()?.get(&id).copied().unwrap_or(0);
        let mut dto = Self::client_dto(id, rec, n);
        dto.version = self.graph.version(&id)?;
        self.changes
            .changed(&crate::keys::contact(id), dto.version);
        Ok(dto)
    }

    /// Remove a contact no project uses. A client of a project stays, because
    /// the project and its invoices still name it.
    pub fn delete_client(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        forbid_edit(p)?;
        let _lock = self.graph.command();
        self.load::<ClientRec>(id, spaces::CLIENT, "contact")?;
        let used = self.project_counts()?.get(&id).copied().unwrap_or(0);
        if used > 0 {
            return Err(SesError::Conflict(format!(
                "This contact is the client of {used} project(s), so it cannot be removed"
            )));
        }
        self.graph.apply(vec![Op::Delete { node: id }])?;
        Ok(())
    }

    /// Add many contacts at once. Each row is tidied, checked, and compared
    /// with the contacts we have and with the rows above it, so a file that
    /// lists one builder twice adds it once. With `dry_run` nothing is saved
    /// and the report says what would happen.
    pub fn import_clients(&self, p: &Principal, req: ImportContacts) -> SesResult<ImportReport> {
        forbid_edit(p)?;
        if req.rows.len() > IMPORT_MAX_ROWS {
            return Err(SesError::Invalid(format!(
                "Import at most {IMPORT_MAX_ROWS} rows at a time"
            )));
        }
        let _lock = self.graph.command();

        /// A contact the import knows about: saved already, or added by an
        /// earlier row of this file.
        struct Known {
            id: Option<NodeRef>,
            info: ContactFields,
            /// Row index that created it, for rows matching an earlier row.
            row: Option<usize>,
            dirty: bool,
            created_at: i64,
        }

        let mut known: Vec<Known> = ClientRec::list(self.graph.as_ref())?
            .into_iter()
            .map(|(id, c)| Known {
                id: Some(id),
                info: c.info,
                row: None,
                dirty: false,
                created_at: c.created_at,
            })
            .collect();

        let mut report = ImportReport {
            dry_run: req.dry_run,
            ..Default::default()
        };
        for (index, raw) in req.rows.iter().enumerate() {
            let tidied = contacts::tidy(raw);
            let mut row = ImportRow {
                index,
                outcome: RowOutcome::Created,
                contact: tidied.fields.clone(),
                matched: None,
                matched_name: None,
                matched_row: None,
                reason: None,
                notes: tidied.notes,
            };
            if let Err(message) = contacts::validate(&tidied.fields) {
                row.outcome = RowOutcome::Invalid;
                row.notes.insert(0, message);
                report.invalid += 1;
                report.rows.push(row);
                continue;
            }

            let separate = req.keep_separate.contains(&index);
            let hit = if req.on_duplicate == DuplicatePolicy::Create || separate {
                None
            } else {
                known.iter().enumerate().find_map(|(i, k)| {
                    contacts::same_contact(&k.info, &tidied.fields).map(|r| (i, r))
                })
            };

            match hit {
                None => {
                    known.push(Known {
                        id: None,
                        info: tidied.fields,
                        row: Some(index),
                        dirty: true,
                        created_at: 0,
                    });
                    report.created += 1;
                }
                Some((i, reason)) => {
                    let k = &mut known[i];
                    row.matched = k.id;
                    row.matched_name = Some(k.info.name.clone());
                    row.reason = Some(reason);
                    row.matched_row = k.row;
                    let changed = match req.on_duplicate {
                        DuplicatePolicy::Skip | DuplicatePolicy::Create => None,
                        DuplicatePolicy::Merge => {
                            Some(contacts::merge_blanks(&mut k.info, &tidied.fields))
                        }
                        DuplicatePolicy::Overwrite => {
                            Some(contacts::overwrite(&mut k.info, &tidied.fields))
                        }
                    };
                    match changed {
                        None => {
                            row.outcome = RowOutcome::Skipped;
                            report.skipped += 1;
                        }
                        Some(fields) if fields.is_empty() => {
                            row.outcome = RowOutcome::Unchanged;
                            report.unchanged += 1;
                        }
                        Some(fields) => {
                            k.dirty = true;
                            row.notes.push(format!("Changes {}", fields.join(", ")));
                            row.contact = k.info.clone();
                            // A row folded into a contact this file adds is
                            // still one new contact, not an update.
                            if k.id.is_some() {
                                row.outcome = RowOutcome::Updated;
                                report.updated += 1;
                            } else {
                                row.outcome = RowOutcome::Unchanged;
                                report.unchanged += 1;
                            }
                        }
                    }
                }
            }
            report.rows.push(row);
        }

        if req.dry_run {
            return Ok(report);
        }

        let now = now_ms();
        let mut ops = Vec::new();
        for k in known.iter().filter(|k| k.dirty) {
            let (id, created_at) = match k.id {
                Some(id) => (id, k.created_at),
                None => (self.graph.alloc_node(spaces::CLIENT)?, now),
            };
            let rec = ClientRec {
                name_key: contacts::name_key(&k.info.name),
                info: k.info.clone(),
                created_at,
                updated_at: now,
            };
            ops.push(rec.body_op(id)?);
            if ops.len() >= IMPORT_CHUNK {
                self.graph.apply(std::mem::take(&mut ops))?;
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(report)
    }

    /// The next project code for `prefix`, counting every project (not only
    /// the ones the caller can see) so two people never get the same code.
    pub fn next_project_code(&self, p: &Principal, prefix: &str) -> SesResult<NextCode> {
        if !p.can_create_projects() {
            return Err(SesError::Forbidden("You cannot start projects".into()));
        }
        let prefix = contacts::tidy_code(prefix);
        if prefix.is_empty() {
            return Err(SesError::Invalid(
                "A client code needs at least one letter".into(),
            ));
        }
        let codes: Vec<String> = ProjectRec::list(self.graph.as_ref())?
            .into_iter()
            .map(|(_, r)| r.code)
            .collect();
        Ok(NextCode {
            code: contacts::next_project_code(&prefix, codes.iter().map(String::as_str)),
        })
    }
}
