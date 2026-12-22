use gtk::{
    gio::{self, DBusConnection},
    glib::{
        Variant,
        variant::{FromVariant, ObjectPath, ToVariant},
    },
};
use lookout::plain_line;
use std::time::{Duration, Instant};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const TEXT: &str = "org.a11y.atspi.Text";
const SELECTION: &str = "org.a11y.atspi.Selection";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const DBUS: &str = "org.freedesktop.DBus";
const FOCUSED: u32 = 1 << 12;
const NULL: &str = "/org/a11y/atspi/null";

type Object = (String, ObjectPath);
pub(crate) type Bounds = (i32, i32, i32, i32);

#[derive(PartialEq)]
pub(crate) struct Owner {
    pub pid: u32,
    pub client: Bounds,
    pub frame: Bounds,
    pub scale: i32,
}

impl Owner {
    fn matches(&self, (x, y, width, height): Bounds) -> Option<bool> {
        let native = (
            x.checked_mul(self.scale)?,
            y.checked_mul(self.scale)?,
            width.checked_mul(self.scale)?,
            height.checked_mul(self.scale)?,
        );
        Some([self.client, self.frame].contains(&native))
    }
}

pub(crate) enum InsertError {
    Changed,
    Unverified,
}

pub(crate) struct Destination {
    bus: DBusConnection,
    owner: Owner,
    field: Field,
}

impl Destination {
    pub(crate) fn find(owner: Owner, point: (i32, i32)) -> Lookup {
        let Some(bus) = accessibility_bus() else {
            return Lookup::Refused;
        };
        match locate(&bus, &owner, point) {
            Some(Found::Nothing) => Lookup::Unknown,
            Some(Found::Editable(object, bounds, state)) => {
                match field(&bus, object, bounds, state) {
                    Some(field) => Lookup::Field(Self { bus, owner, field }),
                    None => Lookup::Refused,
                }
            }
            None => Lookup::Refused,
        }
    }

    pub(crate) fn single_line(&self) -> bool {
        self.field.single_line
    }

    pub(crate) fn unchanged(&self, owner: &Owner, point: (i32, i32)) -> bool {
        self.located(owner, point).is_some()
    }

    pub(crate) fn focused(&self, owner: &Owner, point: (i32, i32)) -> bool {
        self.located(owner, point)
            .is_some_and(|state| state & FOCUSED != 0)
    }

    pub(crate) fn insert(
        self,
        owner: &Owner,
        point: (i32, i32),
        text: &str,
        still_valid: impl FnOnce() -> bool,
    ) -> Result<(), InsertError> {
        if owner != &self.owner || !plain_line(text) {
            return Err(InsertError::Changed);
        }
        let current = resolve(&self.bus, owner, point);
        let args = self
            .field
            .insertion(current.as_ref(), text)
            .ok_or(InsertError::Changed)?;
        if !still_valid() {
            return Err(InsertError::Changed);
        }
        let (name, path) = &self.field.object;
        let inserted = call::<bool>(&self.bus, name, path, EDITABLE, "InsertText", Some(args));
        if inserted == Some(true) {
            Ok(())
        } else {
            Err(InsertError::Unverified)
        }
    }

    fn located(&self, owner: &Owner, point: (i32, i32)) -> Option<u32> {
        if owner != &self.owner {
            return None;
        }
        let Found::Editable(object, bounds, state) = locate(&self.bus, owner, point)? else {
            return None;
        };
        (object == self.field.object && bounds == self.field.bounds).then_some(state)
    }
}

pub(crate) enum Lookup {
    Field(Destination),
    Refused,
    Unknown,
}

#[derive(PartialEq)]
struct Field {
    object: Object,
    bounds: Bounds,
    caret: i32,
    length: i32,
    single_line: bool,
}

impl Field {
    fn insertion(&self, current: Option<&Self>, text: &str) -> Option<Variant> {
        if current != Some(self) {
            return None;
        }
        let bytes = i32::try_from(text.len()).ok()?;
        Some((self.caret, text, bytes).to_variant())
    }
}

enum Found {
    Editable(Object, Bounds, u32),
    Nothing,
}

fn accessibility_bus() -> Option<DBusConnection> {
    let session = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).ok()?;
    let address: String = call(
        &session,
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Bus",
        "GetAddress",
        None,
    )?;
    DBusConnection::for_address_sync(
        &address,
        gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None,
        None::<&gio::Cancellable>,
    )
    .ok()
}

fn call<T: FromVariant>(
    bus: &DBusConnection,
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<Variant>,
) -> Option<T> {
    let (result,) = bus
        .call_sync(
            Some(name),
            path,
            interface,
            method,
            args.as_ref(),
            None,
            gio::DBusCallFlags::NONE,
            350,
            None::<&gio::Cancellable>,
        )
        .ok()?
        .get::<(T,)>()?;
    Some(result)
}

fn locate(bus: &DBusConnection, owner: &Owner, point: (i32, i32)) -> Option<Found> {
    let deadline = Instant::now() + Duration::from_millis(750);
    let Some(mut object) = matching_window(bus, owner, deadline)? else {
        return Some(Found::Nothing);
    };
    for depth in 0..32 {
        if Instant::now() > deadline {
            return None;
        }
        let (name, path) = &object;
        let interfaces: Vec<String> = call(bus, name, path, ACCESSIBLE, "GetInterfaces", None)?;
        if interfaces.iter().any(|i| i == EDITABLE) {
            return inspect(bus, object, point)
                .map(|(object, bounds, state)| Found::Editable(object, bounds, state));
        }
        let child = child_at(bus, &object, &interfaces, point)?;
        if depth == 0 && nothing_below(&object, &child) {
            return Some(Found::Nothing);
        }
        if child.0 != *name || child == object {
            return None;
        }
        object = child;
    }
    None
}

fn matching_window(
    bus: &DBusConnection,
    owner: &Owner,
    deadline: Instant,
) -> Option<Option<Object>> {
    let apps: Vec<Object> = call(
        bus,
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/accessible/root",
        ACCESSIBLE,
        "GetChildren",
        None,
    )?;
    let mut matched = None;
    let mut seen = false;
    for (name, path) in apps {
        if Instant::now() > deadline {
            return None;
        }
        if !name.starts_with(':') {
            continue;
        }
        let pid = connection_pid(bus, &name);
        seen |= pid.is_none_or(|pid| pid == owner.pid);
        if pid != Some(owner.pid) {
            continue;
        }
        let windows: Vec<Object> = call(bus, &name, &path, ACCESSIBLE, "GetChildren", None)?;
        for window in windows {
            if window.0 != name || Instant::now() > deadline {
                return None;
            }
            if frames_owner(bus, owner, &window)? && matched.replace(window).is_some() {
                return None;
            }
        }
    }
    only_match(matched, seen)
}

fn connection_pid(bus: &DBusConnection, name: &str) -> Option<u32> {
    call::<u32>(
        bus,
        DBUS,
        "/org/freedesktop/DBus",
        DBUS,
        "GetConnectionUnixProcessID",
        Some((name,).to_variant()),
    )
}

fn frames_owner(bus: &DBusConnection, owner: &Owner, window: &Object) -> Option<bool> {
    owner.matches(bounds(bus, window)?)
}

fn only_match(matched: Option<Object>, seen: bool) -> Option<Option<Object>> {
    match matched {
        Some(window) => Some(Some(window)),
        None if seen => None,
        None => Some(None),
    }
}

fn bounds(bus: &DBusConnection, object: &Object) -> Option<Bounds> {
    call(
        bus,
        &object.0,
        &object.1,
        COMPONENT,
        "GetExtents",
        Some((0u32,).to_variant()),
    )
}

fn inspect(
    bus: &DBusConnection,
    object: Object,
    (x, y): (i32, i32),
) -> Option<(Object, Bounds, u32)> {
    let (name, path) = &object;
    let role: String = call(bus, name, path, ACCESSIBLE, "GetRoleName", None)?;
    let states: Vec<u32> = call(bus, name, path, ACCESSIBLE, "GetState", None)?;
    let (left, top, width, height) = bounds(bus, &object)?;
    if !editable(&role, &states)
        || !(left..left.checked_add(width)?).contains(&x)
        || !(top..top.checked_add(height)?).contains(&y)
    {
        return None;
    }
    Some((object, (left, top, width, height), *states.first()?))
}

fn editable(role: &str, states: &[u32]) -> bool {
    const EDITABLE: u32 = 1 << 7;
    const ENABLED: u32 = 1 << 8;
    const SENSITIVE: u32 = 1 << 24;
    const SHOWING: u32 = 1 << 25;
    const VISIBLE: u32 = 1 << 30;
    const REQUIRED: u32 = EDITABLE | ENABLED | SENSITIVE | SHOWING | VISIBLE;
    const DEFUNCT: u32 = 1 << 6;
    const READ_ONLY: u32 = 1 << (43 - 32);
    matches!(role, "text" | "entry")
        && matches!(states, [low, high, ..] if low & (REQUIRED | DEFUNCT) == REQUIRED && high & READ_ONLY == 0)
}

fn child_at(
    bus: &DBusConnection,
    (name, path): &Object,
    interfaces: &[String],
    point: (i32, i32),
) -> Option<Object> {
    if interfaces.iter().any(|i| i == SELECTION)
        && call::<String>(bus, name, path, ACCESSIBLE, "GetRoleName", None)? == "page tab list"
    {
        selected_page(bus, name, path)
    } else {
        call(
            bus,
            name,
            path,
            COMPONENT,
            "GetAccessibleAtPoint",
            Some((point.0, point.1, 0u32).to_variant()),
        )
    }
}

fn selected_page(bus: &DBusConnection, name: &str, path: &str) -> Option<Object> {
    let tab: Object = call(
        bus,
        name,
        path,
        SELECTION,
        "GetSelectedChild",
        Some((0i32,).to_variant()),
    )?;
    if tab.0 != name {
        return None;
    }
    let children: Vec<Object> = call(bus, name, &tab.1, ACCESSIBLE, "GetChildren", None)?;
    let [page] = children.try_into().ok()?;
    Some(page)
}

fn nothing_below(window: &Object, child: &Object) -> bool {
    child.0 == window.0 && child.1.as_str() == NULL
}

fn field(bus: &DBusConnection, object: Object, bounds: Bounds, state: u32) -> Option<Field> {
    let (name, path) = &object;
    if call::<i32>(bus, name, path, TEXT, "GetNSelections", None)? != 0 {
        return None;
    }
    let read = |property: &str| {
        call::<Variant>(
            bus,
            name,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some((TEXT, property).to_variant()),
        )?
        .get::<i32>()
    };
    let caret = read("CaretOffset")?;
    let length = read("CharacterCount")?;
    (0..=length).contains(&caret).then_some(Field {
        object,
        bounds,
        caret,
        length,
        single_line: single_line(state),
    })
}

fn single_line(state: u32) -> bool {
    const MULTI_LINE: u32 = 1 << 17;
    const SINGLE_LINE: u32 = 1 << 26;
    state & (SINGLE_LINE | MULTI_LINE) == SINGLE_LINE
}

fn resolve(bus: &DBusConnection, owner: &Owner, point: (i32, i32)) -> Option<Field> {
    let Found::Editable(object, bounds, state) = locate(bus, owner, point)? else {
        return None;
    };
    field(bus, object, bounds, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_accessible_windows_without_rounding_the_native_owner() {
        let owner = Owner {
            pid: 7,
            client: (629, 65, 2580, 1964),
            frame: (620, 60, 2600, 1980),
            scale: 2,
        };
        assert_eq!(owner.matches((310, 30, 1300, 990)), Some(true));
        assert_eq!(owner.matches((314, 32, 1290, 982)), Some(false));
        assert_eq!(owner.matches((315, 33, 1290, 982)), Some(false));
        assert_eq!(owner.matches((i32::MAX, 30, 1300, 990)), None);
        assert!(only_match(None, false).unwrap().is_none());
        assert!(only_match(None, true).is_none());
    }

    #[test]
    fn only_a_single_nonempty_line_can_be_inserted() {
        for text in [
            "", "one\ntwo", "send\r", "\t", "\0", "\u{1b}", "\u{2028}", "\u{2029}",
        ] {
            assert!(!plain_line(text));
        }
        assert!(plain_line(" Hé 👋 wereld "));
    }

    #[test]
    fn only_the_reviewed_field_and_caret_get_an_insertion() {
        let field = || Field {
            object: (":1.1".into(), ObjectPath::try_from("/entry").unwrap()),
            bounds: (20, 10, 300, 40),
            caret: 3,
            length: 5,
            single_line: true,
        };
        let approved = field();
        let text = "hé";
        let args = approved.insertion(Some(&field()), text).unwrap();
        assert_eq!(args.get::<(i32, String, i32)>(), Some((3, text.into(), 3)));
        assert!(approved.insertion(None, text).is_none());
        for changed in [
            Field {
                caret: 4,
                ..field()
            },
            Field {
                length: 6,
                ..field()
            },
            Field {
                bounds: (20, 11, 300, 40),
                ..field()
            },
            Field {
                single_line: false,
                ..field()
            },
            Field {
                object: (":1.1".into(), ObjectPath::try_from("/other").unwrap()),
                ..field()
            },
            Field {
                object: (":1.2".into(), ObjectPath::try_from("/entry").unwrap()),
                ..field()
            },
        ] {
            assert!(approved.insertion(Some(&changed), text).is_none());
        }
    }

    #[test]
    fn rejects_passwords_terminals_and_unavailable_fields() {
        let entry = 1_191_184_768;
        for role in ["text", "entry"] {
            assert!(editable(role, &[entry, 0]));
        }
        for role in ["password text", "terminal", "label", ""] {
            assert!(!editable(role, &[entry, 0]));
        }
        for bit in [7, 8, 24, 25, 30] {
            assert!(!editable("text", &[entry & !(1 << bit), 0]));
        }
        assert!(!editable("entry", &[entry | (1 << 6), 0]));
        assert!(!editable("entry", &[entry, 1 << 11]));
        assert!(!editable("entry", &[entry]));
    }

    #[test]
    fn only_the_null_object_directly_below_the_window_means_nothing_is_exposed() {
        let object = |name: &str, path: &str| (name.into(), ObjectPath::try_from(path).unwrap());
        let window = object(":1.0", "/org/a11y/atspi/accessible/1");
        assert!(nothing_below(&window, &object(":1.0", NULL)));
        assert!(!nothing_below(&window, &object(":1.7", NULL)));
        assert!(!nothing_below(&window, &object("", NULL)));
        assert!(!nothing_below(
            &window,
            &object(":1.0", "/org/a11y/atspi/accessible/2")
        ));
        assert!(!nothing_below(&window, &window));
    }

    #[test]
    fn enter_needs_a_field_marked_single_line_and_not_multi_line() {
        let entry = 1_191_184_768;
        let single = 1 << 26;
        let multi = 1 << 17;
        assert!(single_line(entry));
        assert!(single_line(single | FOCUSED));
        assert!(!single_line(entry & !single));
        assert!(!single_line(entry | multi));
        assert!(!single_line((entry & !single) | multi));
    }
}
