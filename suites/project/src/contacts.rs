//! Contacts: the clients, vendors and consultants the office works with.
//!
//! A contact is stored in the shared `client` space, so every project that
//! names a client already points at a contact. This module is plain Rust
//! (no server, no Dioxus) so the desktop can tidy and preview an import with
//! exactly the same rules the server applies when it saves.
//!
//! The fields mirror the office's `Contacts.xlsx` "Customers" sheet, and
//! `code` is the "Client ID" column of `Project Master.xlsm`: a project code
//! is that code plus a running number that starts at 101 (`WCS250`,
//! `INDH186`). Several contacts can share a "bucket" code such as `INDH`
//! (individual homeowners) or `MISC`.

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

/// What the office uses a contact for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Hash, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum ContactRole {
    #[default]
    #[n(0)]
    Client,
    #[n(1)]
    Vendor,
    #[n(2)]
    Consultant,
    #[n(3)]
    Other,
}

impl ContactRole {
    pub const ALL: [ContactRole; 4] = [
        ContactRole::Client,
        ContactRole::Vendor,
        ContactRole::Consultant,
        ContactRole::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ContactRole::Client => "Client",
            ContactRole::Vendor => "Vendor",
            ContactRole::Consultant => "Consultant",
            ContactRole::Other => "Other",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ContactRole::Client => "client",
            ContactRole::Vendor => "vendor",
            ContactRole::Consultant => "consultant",
            ContactRole::Other => "other",
        }
    }

    /// Read a role from a form value or a spreadsheet cell ("Customer",
    /// "supplier", "Engineer" ...). Unknown text is `None`.
    pub fn parse(text: &str) -> Option<ContactRole> {
        let t = text.trim().to_ascii_lowercase();
        if t.is_empty() {
            return None;
        }
        let any = |words: &[&str]| words.iter().any(|w| t.contains(w));
        if any(&["client", "customer", "owner", "builder", "contractor"]) {
            Some(ContactRole::Client)
        } else if any(&["vendor", "supplier", "supply", "truss", "sub"]) {
            Some(ContactRole::Vendor)
        } else if any(&["consult", "engineer", "architect", "design"]) {
            Some(ContactRole::Consultant)
        } else if t == "other" {
            Some(ContactRole::Other)
        } else {
            None
        }
    }
}

/// Everything you can type about a contact. Used to create, to update, and
/// as one row of an import. Every field but `name` may be blank.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub struct ContactFields {
    /// Business name, or the person's name for an individual.
    #[n(0)]
    pub name: String,
    /// Client ID used to build project codes (`WCS`, `INDH`).
    #[n(1)]
    pub code: String,
    #[n(2)]
    pub role: ContactRole,
    /// The individual you talk to at a business.
    #[n(3)]
    pub contact_person: String,
    #[n(4)]
    pub phone: String,
    #[n(5)]
    pub cell: String,
    #[n(6)]
    pub email: String,
    #[n(7)]
    pub email2: String,
    #[n(8)]
    pub address: String,
    #[n(9)]
    pub city: String,
    #[n(10)]
    pub state: String,
    #[n(11)]
    pub zip: String,
    #[n(12)]
    pub notes: String,
}

/// One column you can import into. The order is the order the mapping screen
/// lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactField {
    Name,
    ContactPerson,
    Code,
    Role,
    Phone,
    Cell,
    Email,
    Email2,
    Address,
    City,
    State,
    Zip,
    Notes,
}

impl ContactField {
    pub const ALL: [ContactField; 13] = [
        ContactField::Name,
        ContactField::ContactPerson,
        ContactField::Code,
        ContactField::Role,
        ContactField::Phone,
        ContactField::Cell,
        ContactField::Email,
        ContactField::Email2,
        ContactField::Address,
        ContactField::City,
        ContactField::State,
        ContactField::Zip,
        ContactField::Notes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ContactField::Name => "Name",
            ContactField::ContactPerson => "Contact person",
            ContactField::Code => "Client code",
            ContactField::Role => "Type",
            ContactField::Phone => "Phone",
            ContactField::Cell => "Cell",
            ContactField::Email => "Email",
            ContactField::Email2 => "Second email",
            ContactField::Address => "Address",
            ContactField::City => "City",
            ContactField::State => "State",
            ContactField::Zip => "ZIP",
            ContactField::Notes => "Notes",
        }
    }

    /// Header words that point at this field, most specific first. Headers
    /// are compared after [`header_key`], so case, spaces and punctuation do
    /// not matter.
    fn synonyms(self) -> &'static [&'static str] {
        match self {
            ContactField::Name => &[
                "businessname",
                "companyname",
                "company",
                "business",
                "clientname",
                "customername",
                "customer",
                "client",
                "organization",
                "name",
                "fullname",
            ],
            ContactField::ContactPerson => &[
                "individualcontact",
                "contactperson",
                "contactname",
                "primarycontact",
                "contact",
                "attention",
                "attn",
                "individual",
            ],
            ContactField::Code => &[
                "clientid",
                "clientcode",
                "projectcode",
                "customercode",
                "customerid",
                "code",
                "prefix",
            ],
            ContactField::Role => &["type", "role", "category", "contacttype", "kind"],
            ContactField::Phone => &[
                "phonenumber",
                "phone",
                "officephone",
                "workphone",
                "businessphone",
                "telephone",
                "tel",
                "phone1",
            ],
            ContactField::Cell => &[
                "cellphone",
                "cell",
                "mobile",
                "mobilephone",
                "cellnumber",
                "phone2",
            ],
            ContactField::Email => &[
                "email",
                "emailaddress",
                "email1",
                "e-mail",
                "mail",
                "billingemail",
            ],
            ContactField::Email2 => &["email2", "secondemail", "otheremail", "altemail"],
            ContactField::Address => &[
                "billingaddress",
                "address",
                "streetaddress",
                "street",
                "mailingaddress",
                "address1",
            ],
            ContactField::City => &["city", "town", "billingcity"],
            ContactField::State => &["state", "st", "province", "region", "billingstate"],
            ContactField::Zip => &["zip", "zipcode", "postalcode", "postcode", "billingzip"],
            ContactField::Notes => &["notes", "note", "comments", "comment", "memo"],
        }
    }

    pub fn get(self, c: &ContactFields) -> String {
        match self {
            ContactField::Name => c.name.clone(),
            ContactField::ContactPerson => c.contact_person.clone(),
            ContactField::Code => c.code.clone(),
            ContactField::Role => c.role.label().to_string(),
            ContactField::Phone => c.phone.clone(),
            ContactField::Cell => c.cell.clone(),
            ContactField::Email => c.email.clone(),
            ContactField::Email2 => c.email2.clone(),
            ContactField::Address => c.address.clone(),
            ContactField::City => c.city.clone(),
            ContactField::State => c.state.clone(),
            ContactField::Zip => c.zip.clone(),
            ContactField::Notes => c.notes.clone(),
        }
    }

    pub fn set(self, c: &mut ContactFields, value: &str) {
        let v = value.to_string();
        match self {
            ContactField::Name => c.name = v,
            ContactField::ContactPerson => c.contact_person = v,
            ContactField::Code => c.code = v,
            ContactField::Role => {
                if let Some(role) = ContactRole::parse(value) {
                    c.role = role;
                }
            }
            ContactField::Phone => c.phone = v,
            ContactField::Cell => c.cell = v,
            ContactField::Email => c.email = v,
            ContactField::Email2 => c.email2 = v,
            ContactField::Address => c.address = v,
            ContactField::City => c.city = v,
            ContactField::State => c.state = v,
            ContactField::Zip => c.zip = v,
            ContactField::Notes => c.notes = v,
        }
    }
}

/// `" Individual contact "` -> `individualcontact`.
pub fn header_key(header: &str) -> String {
    header
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// For each importable field, the column it most likely comes from. Exact
/// header matches win over partial ones, and a column is used once.
pub fn guess_mapping(headers: &[String]) -> Vec<(ContactField, Option<usize>)> {
    let keys: Vec<String> = headers.iter().map(|h| header_key(h)).collect();
    let mut used = vec![false; keys.len()];
    let mut out: Vec<(ContactField, Option<usize>)> =
        ContactField::ALL.iter().map(|f| (*f, None)).collect();

    // Pass 1: exact matches, in synonym order. Pass 2: a header that starts
    // with a synonym ("Phone number (office)").
    for exact in [true, false] {
        for slot in out.iter_mut() {
            if slot.1.is_some() {
                continue;
            }
            'syn: for syn in slot.0.synonyms() {
                for (i, key) in keys.iter().enumerate() {
                    if used[i] || key.is_empty() {
                        continue;
                    }
                    let hit = if exact {
                        key == syn
                    } else {
                        syn.len() >= 4 && key.starts_with(syn)
                    };
                    if hit {
                        slot.1 = Some(i);
                        used[i] = true;
                        break 'syn;
                    }
                }
            }
        }
    }
    out
}

/// Pull the address out of `Kira Allen <kira@example.com>` or `mailto:...`.
fn bare_email(s: &str) -> String {
    let s = s.trim();
    let s = match (s.find('<'), s.rfind('>')) {
        (Some(a), Some(b)) if b > a => &s[a + 1..b],
        _ => s,
    };
    s.trim_start_matches("mailto:")
        .trim_matches(|c: char| c == '<' || c == '>' || c == ',' || c == ';' || c.is_whitespace())
        .to_ascii_lowercase()
}

/// `a@x.com; b@y.com` -> the two addresses. One address (or none) -> `None`.
fn two_emails(s: &str) -> Option<(String, String)> {
    let parts: Vec<String> = s
        .split(|c: char| c == ';' || c == ',' || c == '/' || c.is_whitespace())
        .map(bare_email)
        .filter(|p| looks_like_email(p))
        .collect();
    match parts.as_slice() {
        [a, b, ..] if a != b => Some((a.clone(), b.clone())),
        _ => None,
    }
}

fn looks_like_email(s: &str) -> bool {
    let s = s.trim();
    match s.split_once('@') {
        Some((user, host)) => !user.is_empty() && host.contains('.') && !s.contains(' '),
        None => false,
    }
}

/// `8013776303` or `(801) 377.6303` -> `801-377-6303`. Anything that is not a
/// plain 10 or 11 digit US number is kept as typed.
pub fn tidy_phone(s: &str) -> String {
    let s = s.trim();
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let only_number = s
        .chars()
        .all(|c| c.is_ascii_digit() || " ()-.+".contains(c));
    let d = match digits.len() {
        11 if digits.starts_with('1') => &digits[1..],
        10 => &digits[..],
        _ => return s.to_string(),
    };
    if !only_number {
        return s.to_string();
    }
    format!("{}-{}-{}", &d[0..3], &d[3..6], &d[6..10])
}

/// Upper-case letters and digits only: `bcc??` -> `BCC`.
pub fn tidy_code(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .take(10)
        .collect()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Placeholder cells that mean "nothing": `-`, `?????`, `n/a`.
fn is_placeholder(s: &str) -> bool {
    let t = s.trim();
    t.is_empty()
        || t.chars().all(|c| matches!(c, '-' | '?' | '.' | '_'))
        || t.eq_ignore_ascii_case("n/a")
        || t.eq_ignore_ascii_case("na")
        || t.eq_ignore_ascii_case("none")
}

/// What [`tidy`] changed, in words the person reading the preview can follow.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidied {
    pub fields: ContactFields,
    pub notes: Vec<String>,
}

/// Clean up a contact the way a careful person would before saving it.
///
/// Real spreadsheets drift: in the office's own Customers sheet an email
/// sometimes sits in the address column and a street address in the email
/// column. Those are swapped back here, and each fix is reported so the
/// preview can show it.
pub fn tidy(input: &ContactFields) -> Tidied {
    let mut notes = Vec::new();
    let mut c = input.clone();
    for f in ContactField::ALL {
        if f == ContactField::Role {
            continue;
        }
        let v = f.get(&c);
        let cleaned = if is_placeholder(&v) {
            String::new()
        } else if f == ContactField::Notes {
            v.trim().to_string()
        } else {
            squash(&v)
        };
        f.set(&mut c, &cleaned);
    }

    // A missing business name: an individual's name is the contact's name.
    if c.name.is_empty() && !c.contact_person.is_empty() {
        c.name = c.contact_person.clone();
        notes.push("Used the contact person as the name".into());
    }

    // Emails: strip display names, and put emails and street addresses back
    // in their own columns.
    if let Some((first, second)) = two_emails(&c.email) {
        c.email = first;
        if c.email2.is_empty() {
            c.email2 = second;
            notes.push("Split two emails into Email and Second email".into());
        }
    }
    for slot in [&mut c.email, &mut c.email2] {
        if looks_like_email(&bare_email(slot)) {
            *slot = bare_email(slot);
        }
    }
    let email_ok = looks_like_email(&c.email);
    if !c.email.is_empty() && !email_ok && c.email == c.address {
        // The same street address pasted into both columns.
        c.email.clear();
    } else if !c.email.is_empty() && !email_ok {
        if looks_like_email(&bare_email(&c.address)) {
            std::mem::swap(&mut c.email, &mut c.address);
            c.email = bare_email(&c.email);
            notes.push("Swapped the email and address columns".into());
        } else if c.address.is_empty() && c.email.chars().any(|ch| ch.is_ascii_digit()) {
            c.address = std::mem::take(&mut c.email);
            notes.push("Moved a street address out of the email column".into());
        } else {
            let moved = std::mem::take(&mut c.email);
            c.notes = join_note(&c.notes, &moved);
            notes.push(format!("\"{moved}\" is not an email; kept it in notes"));
        }
    }
    if looks_like_email(&bare_email(&c.address)) {
        let addr = bare_email(&c.address);
        if addr == c.email || addr == c.email2 {
            // The email pasted into the address column too: just drop it.
            c.address.clear();
        } else if c.email.is_empty() {
            c.email = addr;
            c.address.clear();
            notes.push("Moved an email out of the address column".into());
        } else if c.email2.is_empty() {
            c.email2 = addr;
            c.address.clear();
            notes.push("Moved an email out of the address column".into());
        }
    }
    if !c.email2.is_empty() && !looks_like_email(&c.email2) {
        let moved = std::mem::take(&mut c.email2);
        c.notes = join_note(&c.notes, &moved);
        notes.push(format!("\"{moved}\" is not an email; kept it in notes"));
    }
    if !c.email2.is_empty() && c.email2 == c.email {
        c.email2.clear();
    }
    if c.email.is_empty() && !c.email2.is_empty() {
        c.email = std::mem::take(&mut c.email2);
    }

    let (phone, cell) = (tidy_phone(&c.phone), tidy_phone(&c.cell));
    c.phone = phone;
    c.cell = cell;
    if !c.cell.is_empty() && c.cell == c.phone {
        c.cell.clear();
    }

    let code = tidy_code(&c.code);
    if code != c.code && !c.code.is_empty() {
        notes.push(format!("Client code {} became {code}", c.code));
    }
    c.code = code;

    if c.state.chars().count() == 2 {
        c.state = c.state.to_ascii_uppercase();
    }
    // Excel stores ZIP codes as numbers, which loses a leading zero.
    if c.zip.len() == 4 && c.zip.chars().all(|ch| ch.is_ascii_digit()) {
        c.zip = format!("0{}", c.zip);
    }

    Tidied { fields: c, notes }
}

fn join_note(existing: &str, add: &str) -> String {
    if existing.is_empty() {
        add.to_string()
    } else {
        format!("{existing}\n{add}")
    }
}

/// Field limits. The server enforces them; the preview shows them early.
pub fn validate(c: &ContactFields) -> Result<(), String> {
    if c.name.trim().is_empty() {
        return Err("Name is required".into());
    }
    if c.name.chars().count() > 200 {
        return Err("Name is too long".into());
    }
    for f in ContactField::ALL {
        let limit = if f == ContactField::Notes { 4000 } else { 300 };
        if f.get(c).chars().count() > limit {
            return Err(format!("{} is too long", f.label()));
        }
    }
    Ok(())
}

/// `"Heritage Homes, LLC"` and `"heritage homes llc"` compare equal.
pub fn name_key(s: &str) -> String {
    let lower: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let words: Vec<&str> = lower
        .split_whitespace()
        .filter(|w| !matches!(*w, "llc" | "inc" | "co" | "corp" | "ltd" | "the" | "llp"))
        .collect();
    words.join(" ")
}

/// Why an incoming contact is taken to be one we already have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    SameEmail,
    SameName,
}

impl MatchReason {
    pub fn label(self) -> &'static str {
        match self {
            MatchReason::SameEmail => "same email",
            MatchReason::SameName => "same name and contact person",
        }
    }
}

/// Is `b` the same contact as `a`? Same email wins. Otherwise the names must
/// match and the contact people must not disagree (a blank one agrees with
/// anyone), so two people at one builder stay two contacts.
pub fn same_contact(a: &ContactFields, b: &ContactFields) -> Option<MatchReason> {
    let emails = |c: &ContactFields| {
        [&c.email, &c.email2]
            .into_iter()
            .filter(|e| !e.is_empty())
            .map(|e| e.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let (ea, eb) = (emails(a), emails(b));
    let same_name = name_key(&a.name) == name_key(&b.name) && !name_key(&a.name).is_empty();
    if ea.iter().any(|e| eb.contains(e)) {
        // A shared office inbox (ap@, info@) across different businesses is
        // not the same contact.
        if same_name || name_key(&a.contact_person) == name_key(&b.contact_person) {
            return Some(MatchReason::SameEmail);
        }
    }
    if same_name {
        let (pa, pb) = (name_key(&a.contact_person), name_key(&b.contact_person));
        if pa.is_empty() || pb.is_empty() || pa == pb {
            return Some(MatchReason::SameName);
        }
    }
    None
}

/// Fill the blanks in `into` from `from`. Returns the labels of the fields it
/// filled.
pub fn merge_blanks(into: &mut ContactFields, from: &ContactFields) -> Vec<&'static str> {
    let mut filled = Vec::new();
    for f in ContactField::ALL {
        if f == ContactField::Role {
            continue;
        }
        let (cur, new) = (f.get(into), f.get(from));
        if cur.trim().is_empty() && !new.trim().is_empty() {
            f.set(into, &new);
            filled.push(f.label());
        }
    }
    filled
}

/// Replace every field `from` has a value for.
pub fn overwrite(into: &mut ContactFields, from: &ContactFields) -> Vec<&'static str> {
    let mut changed = Vec::new();
    for f in ContactField::ALL {
        let new = f.get(from);
        if f == ContactField::Role {
            if into.role != from.role {
                into.role = from.role;
                changed.push(f.label());
            }
            continue;
        }
        if !new.trim().is_empty() && f.get(into) != new {
            f.set(into, &new);
            changed.push(f.label());
        }
    }
    changed
}

/// What to do with a row that matches a contact we already have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicatePolicy {
    /// Leave the existing contact alone.
    #[default]
    Skip,
    /// Fill in only the existing contact's blank fields.
    Merge,
    /// Replace the existing contact's fields with the row's non-blank ones.
    Overwrite,
    /// Add the row as a separate contact anyway.
    Create,
}

impl DuplicatePolicy {
    pub const ALL: [DuplicatePolicy; 4] = [
        DuplicatePolicy::Skip,
        DuplicatePolicy::Merge,
        DuplicatePolicy::Overwrite,
        DuplicatePolicy::Create,
    ];

    pub fn id(self) -> &'static str {
        match self {
            DuplicatePolicy::Skip => "skip",
            DuplicatePolicy::Merge => "merge",
            DuplicatePolicy::Overwrite => "overwrite",
            DuplicatePolicy::Create => "create",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DuplicatePolicy::Skip => "Skip it (keep what we have)",
            DuplicatePolicy::Merge => "Fill in blanks only",
            DuplicatePolicy::Overwrite => "Overwrite with the file's values",
            DuplicatePolicy::Create => "Add it as another contact",
        }
    }

    pub fn from_id(id: &str) -> DuplicatePolicy {
        DuplicatePolicy::ALL
            .into_iter()
            .find(|p| p.id() == id)
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportContacts {
    pub rows: Vec<ContactFields>,
    #[serde(default)]
    pub on_duplicate: DuplicatePolicy,
    /// Rows (by position in `rows`) to add as their own contact even though
    /// they match one: the person looked and said "these are different".
    #[serde(default)]
    pub keep_separate: Vec<usize>,
    /// Work out what would happen without saving anything.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowOutcome {
    Created,
    Updated,
    Unchanged,
    Skipped,
    Invalid,
}

impl RowOutcome {
    pub fn label(self, dry_run: bool) -> &'static str {
        match (self, dry_run) {
            (RowOutcome::Created, true) => "New",
            (RowOutcome::Created, false) => "Added",
            (RowOutcome::Updated, true) => "Will update",
            (RowOutcome::Updated, false) => "Updated",
            (RowOutcome::Unchanged, _) => "No change",
            (RowOutcome::Skipped, _) => "Duplicate, skipped",
            (RowOutcome::Invalid, _) => "Problem",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportRow {
    /// Position in the request's `rows`.
    pub index: usize,
    pub outcome: RowOutcome,
    /// The contact as it will be (or was) saved.
    pub contact: ContactFields,
    /// The existing contact (or earlier row in this file) it matched.
    pub matched: Option<NodeRef>,
    pub matched_name: Option<String>,
    /// When it matched an earlier row of the same import: that row's index.
    #[serde(default)]
    pub matched_row: Option<usize>,
    pub reason: Option<MatchReason>,
    /// Clean-ups and what changed, for the preview.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub dry_run: bool,
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub invalid: usize,
    pub rows: Vec<ImportRow>,
}

/// The next project code for `prefix`: one past the highest number already
/// used with that prefix, starting at 101 the way Project Master does
/// (`=COUNTIF(...)+100`). `existing` is every project code there is.
pub fn next_project_code<'a>(prefix: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let prefix = tidy_code(prefix);
    let mut highest = 100u32;
    for code in existing {
        let code = code.trim();
        if code.len() <= prefix.len() || !code[..prefix.len()].eq_ignore_ascii_case(&prefix) {
            continue;
        }
        let rest = &code[prefix.len()..];
        // `INDH186` has number 186; `INDHX1` is another prefix.
        if let Ok(n) = rest.parse::<u32>() {
            highest = highest.max(n);
        }
    }
    format!("{prefix}{}", highest + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, person: &str, email: &str) -> ContactFields {
        ContactFields {
            name: name.into(),
            contact_person: person.into(),
            email: email.into(),
            ..Default::default()
        }
    }

    #[test]
    fn maps_the_office_customer_sheet_headers() {
        let headers: Vec<String> = [
            "Business Name",
            " Individual contact ",
            "Project Code",
            "Phone number",
            "Email",
            "Billing Address",
            "city",
            "state",
            "zip",
            "cell phone",
            "email2",
            "NOTES",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let map = guess_mapping(&headers);
        let at = |f: ContactField| map.iter().find(|(g, _)| *g == f).unwrap().1;
        assert_eq!(at(ContactField::Name), Some(0));
        assert_eq!(at(ContactField::ContactPerson), Some(1));
        assert_eq!(at(ContactField::Code), Some(2));
        assert_eq!(at(ContactField::Phone), Some(3));
        assert_eq!(at(ContactField::Email), Some(4));
        assert_eq!(at(ContactField::Address), Some(5));
        assert_eq!(at(ContactField::City), Some(6));
        assert_eq!(at(ContactField::State), Some(7));
        assert_eq!(at(ContactField::Zip), Some(8));
        assert_eq!(at(ContactField::Cell), Some(9));
        assert_eq!(at(ContactField::Email2), Some(10));
        assert_eq!(at(ContactField::Notes), Some(11));
        assert_eq!(at(ContactField::Role), None);
    }

    #[test]
    fn maps_a_typical_export() {
        let headers: Vec<String> = ["First Name", "Company", "E-mail Address", "Mobile Phone"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let map = guess_mapping(&headers);
        let at = |f: ContactField| map.iter().find(|(g, _)| *g == f).unwrap().1;
        assert_eq!(at(ContactField::Name), Some(1));
        assert_eq!(at(ContactField::Email), Some(2));
        assert_eq!(at(ContactField::Cell), Some(3));
    }

    #[test]
    fn swaps_email_and_address_back() {
        // Real rows from the Customers sheet.
        let t = tidy(&ContactFields {
            name: "JZW Architects".into(),
            email: "135 E Center Street".into(),
            address: "jamesc@jzw-a.com".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "jamesc@jzw-a.com");
        assert_eq!(t.fields.address, "135 E Center Street");
        assert!(!t.notes.is_empty());

        let t = tidy(&ContactFields {
            name: "Ace Constrution".into(),
            email: "ace.construction0@gmail.com".into(),
            address: "ace.construction0@gmail.com".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "ace.construction0@gmail.com");
        assert_eq!(t.fields.address, "");

        let t = tidy(&ContactFields {
            name: "Kira Allen".into(),
            email: "Kira Allen <kira.d.allen3@gmail.com>".into(),
            address: "Kira Allen <kira.d.allen3@gmail.com>".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "kira.d.allen3@gmail.com");
        assert_eq!(t.fields.address, "");

        let t = tidy(&ContactFields {
            name: "Adis Algic".into(),
            email: "2825 S Brixham Way".into(),
            address: "2825 S Brixham Way".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "");
        assert_eq!(t.fields.address, "2825 S Brixham Way");
    }

    #[test]
    fn tidies_messy_email_cells() {
        let t = tidy(&ContactFields {
            name: "Ander Built Homes".into(),
            email: "<office@anderbuilthomes.com".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "office@anderbuilthomes.com");
        let t = tidy(&ContactFields {
            name: "Two".into(),
            email: "a@x.com; B@y.com".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.email, "a@x.com");
        assert_eq!(t.fields.email2, "b@y.com");
    }

    #[test]
    fn tidies_placeholders_phones_and_codes() {
        let t = tidy(&ContactFields {
            name: "?????".into(),
            contact_person: " Larson  ICF general contractor ".into(),
            phone: "8018899716".into(),
            cell: "(801) 889-9716".into(),
            code: "bcc??".into(),
            city: "-".into(),
            state: "ut".into(),
            zip: "8431".into(),
            ..Default::default()
        });
        assert_eq!(t.fields.name, "Larson ICF general contractor");
        assert_eq!(t.fields.phone, "801-889-9716");
        assert_eq!(t.fields.cell, "");
        assert_eq!(t.fields.code, "BCC");
        assert_eq!(t.fields.city, "");
        assert_eq!(t.fields.state, "UT");
        assert_eq!(t.fields.zip, "08431");
        assert_eq!(tidy_phone("ext 22"), "ext 22");
    }

    #[test]
    fn matching_keeps_two_people_at_one_business_apart() {
        let a = row("Heritage Homes", "Jim", "");
        let b = row("Heritage Homes, LLC", "Sara", "");
        assert_eq!(same_contact(&a, &b), None);
        let c = row("heritage homes", "", "");
        assert_eq!(same_contact(&a, &c), Some(MatchReason::SameName));
        let d = row("Heritage", "Jim", "JIM@HH.COM");
        let e = row("Heritage Homes", "Jim", "jim@hh.com");
        assert_eq!(same_contact(&d, &e), Some(MatchReason::SameEmail));
        // A shared inbox at two unrelated businesses is not a match.
        let f = row("Pan Homes", "Al", "ap@pbs3.com");
        let g = row("Stock Components", "Bo", "ap@pbs3.com");
        assert_eq!(same_contact(&f, &g), None);
    }

    #[test]
    fn merge_fills_blanks_and_overwrite_replaces() {
        let mut have = row("Acme", "Jo", "jo@acme.com");
        let incoming = ContactFields {
            phone: "801-555-1234".into(),
            email: "other@acme.com".into(),
            ..row("Acme", "Jo", "")
        };
        let filled = merge_blanks(&mut have, &incoming);
        assert_eq!(filled, vec!["Phone"]);
        assert_eq!(have.email, "jo@acme.com");
        let changed = overwrite(&mut have, &incoming);
        assert_eq!(changed, vec!["Email"]);
        assert_eq!(have.email, "other@acme.com");
    }

    #[test]
    fn next_code_follows_project_master() {
        let codes = ["WCS249", "WCS250", "INDH186", "wcsx209", "MISC143"];
        assert_eq!(next_project_code("WCS", codes), "WCS251");
        assert_eq!(next_project_code("indh", codes), "INDH187");
        assert_eq!(next_project_code("NEW", codes), "NEW101");
        assert_eq!(next_project_code("WCSX", codes), "WCSX210");
    }

    #[test]
    fn roles_from_free_text() {
        assert_eq!(ContactRole::parse("Customer"), Some(ContactRole::Client));
        assert_eq!(ContactRole::parse("Supplier"), Some(ContactRole::Vendor));
        assert_eq!(
            ContactRole::parse("Architect"),
            Some(ContactRole::Consultant)
        );
        assert_eq!(ContactRole::parse("?"), None);
    }
}
