// One request, one system-bus connection. Discovery and the pairing agent
// belong to this connection, not to the firmware's interactive bluetoothctl.
#include <gio/gio.h>
#include <stdio.h>
#include <string.h>

#define HCI "/org/bluez/hci0"
#define ADAPTER "org.bluez.Adapter1"
#define DEVICE "org.bluez.Device1"
#define AGENT "/retroflux/agent"
#define OBJECTS "org.freedesktop.DBus.ObjectManager"
#define PROPS "org.freedesktop.DBus.Properties"
#define TABLE "a{oa{sa{sv}}}"

static GDBusConnection *bus;
static GError *error;

static GVariant *call(const char *path, const char *iface, const char *method, GVariant *args,
                      const char *reply, int timeout) {
    return g_dbus_connection_call_sync(bus, "org.bluez", path, iface, method, args,
                                       G_VARIANT_TYPE(reply), G_DBUS_CALL_FLAGS_NO_AUTO_START, timeout,
                                       NULL, &error);
}

static gboolean change(const char *path, const char *iface, const char *method, GVariant *args) {
    g_autoptr(GVariant) result = call(path, iface, method, args, "()", 15000);
    return result != NULL;
}

static gboolean set_bool(const char *path, const char *iface, const char *key, gboolean value) {
    return change(path, PROPS, "Set", g_variant_new("(ssv)", iface, key, g_variant_new_boolean(value)));
}

static gboolean valid_address(const char *s) {
    if (!s || strlen(s) != 17) return FALSE;
    for (int i = 0; i < 17; i++)
        if (i % 3 == 2 ? s[i] != ':' : !g_ascii_isxdigit(s[i])) return FALSE;
    return TRUE;
}

static const char *boolean(gboolean value) { return value ? "true" : "false"; }

static gboolean flag(GVariant *props, const char *key) {
    gboolean value = FALSE;
    g_variant_lookup(props, key, "b", &value);
    return value;
}

static gboolean audio_sink(GVariant *props) {
    g_autoptr(GVariant) uuids = g_variant_lookup_value(props, "UUIDs", G_VARIANT_TYPE("as"));
    if (!uuids) return FALSE;
    GVariantIter iter;
    const char *uuid;
    g_variant_iter_init(&iter, uuids);
    while (g_variant_iter_next(&iter, "&s", &uuid))
        if (!g_ascii_strcasecmp(uuid, "0000110b-0000-1000-8000-00805f9b34fb")) return TRUE;
    return FALSE;
}

// D-Bus strings are UTF-8. Names are untrusted, including line breaks and
// control characters; never let one name create a second shui list item.
static void print_name(const char *name, gboolean menu) {
    for (const unsigned char *p = (const unsigned char *)name; *p; p++) {
        if (menu)
            putchar(*p < 32 || *p == 127 ? ' ' : *p);
        else if (*p < 32)
            printf("\\u%04x", *p);
        else {
            if (*p == '"' || *p == '\\') putchar('\\');
            putchar(*p);
        }
    }
}

static void list(GVariant *objects, gboolean powered, gboolean menu) {
    if (!menu) printf("{\"enabled\":%s,\"devices\":[", boolean(powered));
    gboolean first = TRUE;
    GVariantIter iter;
    const char *path;
    GVariant *interfaces;
    g_variant_iter_init(&iter, objects);
    while (g_variant_iter_next(&iter, "{&o@a{sa{sv}}}", &path, &interfaces)) {
        g_autoptr(GVariant) props = g_variant_lookup_value(interfaces, DEVICE, NULL);
        g_variant_unref(interfaces);
        const char *address, *name;
        if (!props || !g_str_has_prefix(path, HCI "/dev_") ||
            !g_variant_lookup(props, "Address", "&s", &address) || !valid_address(address))
            continue;
        if (!g_variant_lookup(props, "Alias", "&s", &name) || !*name) name = address;
        gboolean paired = flag(props, "Paired"), connected = flag(props, "Connected");
        if (menu) {
            printf("%c%s=%s  ",
                   connected ? 'c'
                   : paired  ? 'p'
                             : 'n',
                   address,
                   connected ? "Connected"
                   : paired  ? "Saved"
                             : "Available");
            print_name(name, TRUE);
            printf("  (%s)\n", address + 12);
        } else {
            printf("%s{\"address\":\"%s\",\"name\":\"", first ? "" : ",", address);
            print_name(name, FALSE);
            printf("\",\"paired\":%s,\"trusted\":%s,\"connected\":%s,\"audio\":%s}", boolean(paired),
                   boolean(flag(props, "Trusted")), boolean(connected), boolean(audio_sink(props)));
            first = FALSE;
        }
    }
    if (!menu) puts("]}");
}

// Only answer Just Works authorization for the explicitly selected device.
// No default agent, PIN guessing, discoverable mode or numeric confirmation.
static void authorize(GDBusConnection *connection, const char *sender, const char *path,
                      const char *iface, const char *method, GVariant *parameters,
                      GDBusMethodInvocation *invocation, gpointer target) {
    (void)connection;
    (void)sender;
    (void)path;
    (void)iface;
    (void)method;
    const char *device;
    g_variant_get_child(parameters, 0, "&o", &device);
    if (g_str_equal(device, target))
        g_dbus_method_invocation_return_value(invocation, NULL);
    else
        g_dbus_method_invocation_return_dbus_error(invocation, "org.bluez.Error.Rejected",
                                                   "Not selected");
}

static void paired(GObject *source, GAsyncResult *result, gpointer loop) {
    g_autoptr(GVariant) reply = g_dbus_connection_call_finish(G_DBUS_CONNECTION(source), result, &error);
    (void)reply;
    g_main_loop_quit(loop);
}

static gboolean pair(const char *path) {
    static const GDBusInterfaceVTable vtable = {.method_call = authorize};
    g_autoptr(GDBusNodeInfo) info = g_dbus_node_info_new_for_xml(
        "<node><interface name='org.bluez.Agent1'>"
        "<method name='RequestAuthorization'><arg type='o'/></method>"
        "<method name='AuthorizeService'><arg type='o'/><arg type='s'/></method>"
        "</interface></node>",
        &error);
    if (!info || !g_dbus_connection_register_object(bus, AGENT, info->interfaces[0], &vtable,
                                                    (gpointer)path, NULL, &error))
        return FALSE;
    if (!change("/org/bluez", "org.bluez.AgentManager1", "RegisterAgent",
                g_variant_new("(os)", AGENT, "NoInputNoOutput")))
        return FALSE;
    g_autoptr(GMainLoop) loop = g_main_loop_new(NULL, FALSE);
    g_dbus_connection_call(bus, "org.bluez", path, DEVICE, "Pair", NULL, G_VARIANT_TYPE_UNIT,
                           G_DBUS_CALL_FLAGS_NO_AUTO_START, 45000, NULL, paired, loop);
    g_main_loop_run(loop);
    return !error;
}

static GVariant *snapshot(gboolean *powered) {
    g_autoptr(GVariant) reply = call("/", OBJECTS, "GetManagedObjects", NULL, "(" TABLE ")", 3000);
    if (!reply) return NULL;
    g_autoptr(GVariant) objects = g_variant_get_child_value(reply, 0);
    g_autoptr(GVariant) interfaces = g_variant_lookup_value(objects, HCI, NULL);
    g_autoptr(GVariant) adapter = interfaces ? g_variant_lookup_value(interfaces, ADAPTER, NULL) : NULL;
    if (!adapter || !g_variant_lookup(adapter, "Powered", "b", powered)) return NULL;
    return g_steal_pointer(&objects);
}

static GVariant *device(GVariant *objects, const char *path) {
    g_autoptr(GVariant) interfaces = g_variant_lookup_value(objects, path, NULL);
    return interfaces ? g_variant_lookup_value(interfaces, DEVICE, NULL) : NULL;
}

// BlueALSA 3 (Brick) exposes Manager1.GetPCMs; 4 (V) uses ObjectManager.
// A connected headset alone is not proof that a playback PCM exists.
static gboolean playback_ready(const char *path) {
    for (int legacy = 0; legacy <= 1; legacy++) {
        g_autoptr(GVariant) result = g_dbus_connection_call_sync(
            bus, "org.bluealsa", "/org/bluealsa", legacy ? "org.bluealsa.Manager1" : OBJECTS,
            legacy ? "GetPCMs" : "GetManagedObjects", NULL,
            G_VARIANT_TYPE(legacy ? "(a{oa{sv}})" : "(" TABLE ")"), G_DBUS_CALL_FLAGS_NO_AUTO_START,
            1500, NULL, NULL);
        if (!result) continue;
        if (!path) return TRUE; // Manager ready, even before the first connection.
        g_autoptr(GVariant) table = g_variant_get_child_value(result, 0);
        for (gsize i = 0; i < g_variant_n_children(table); i++) {
            g_autoptr(GVariant) entry = g_variant_get_child_value(table, i);
            g_autoptr(GVariant) data = g_variant_get_child_value(entry, 1);
            g_autoptr(GVariant) pcm =
                legacy ? g_variant_ref(data) : g_variant_lookup_value(data, "org.bluealsa.PCM1", NULL);
            const char *dev, *transport, *mode;
            if (pcm && g_variant_lookup(pcm, "Device", "&o", &dev) && g_str_equal(dev, path) &&
                g_variant_lookup(pcm, "Transport", "&s", &transport) &&
                g_str_equal(transport, "A2DP-source") && g_variant_lookup(pcm, "Mode", "&s", &mode) &&
                g_str_equal(mode, "sink"))
                return TRUE;
        }
        return FALSE;
    }
    return FALSE;
}

static gboolean wait_audio(const char *path) {
    gint64 deadline = g_get_monotonic_time() + 2 * G_USEC_PER_SEC;
    do {
        if (playback_ready(path)) return TRUE;
        g_usleep(100000);
    } while (g_get_monotonic_time() < deadline);
    return FALSE;
}

static gboolean operate(const char *op, const char *path, GVariant *props) {
    if (g_str_equal(op, "forget"))
        return change(HCI, ADAPTER, "RemoveDevice", g_variant_new("(o)", path));
    if (g_str_equal(op, "disconnect"))
        return !flag(props, "Connected") || change(path, DEVICE, "Disconnect", NULL);
    if (g_str_equal(op, "resume") && !flag(props, "Trusted")) return FALSE;
    g_autoptr(GVariant) updated = NULL;
    if (!flag(props, "Paired")) {
        if (!g_str_equal(op, "pair") || !pair(path)) return FALSE;
        gboolean powered;
        g_autoptr(GVariant) objects = snapshot(&powered);
        updated = objects ? device(objects, path) : NULL;
        if (!updated || !flag(updated, "Paired")) return FALSE;
        props = updated;
    }
    if (!flag(props, "Trusted") && !set_bool(path, DEVICE, "Trusted", TRUE)) return FALSE;
    return flag(props, "Connected") || change(path, DEVICE, "Connect", NULL);
}

static gboolean run(const char *op, const char *arg) {
    gboolean powered;
    g_autoptr(GVariant) objects = snapshot(&powered);
    if (!objects) return FALSE;
    if (g_str_equal(op, "powered")) {
        puts(boolean(powered));
        return TRUE;
    }
    if (g_str_equal(op, "status") || g_str_equal(op, "menu")) {
        list(objects, powered, g_str_equal(op, "menu"));
        return TRUE;
    }
    if (g_str_equal(op, "power")) {
        gboolean desired = g_str_equal(arg, "true");
        if (powered != desired && !set_bool(HCI, ADAPTER, "Powered", desired)) return FALSE;
        g_autoptr(GVariant) after = snapshot(&powered);
        return after && powered == desired;
    }
    if (!powered) return FALSE;
    if (g_str_equal(op, "wait-audio")) return wait_audio(NULL);
    if (g_str_equal(op, "scan")) {
        if (!change(HCI, ADAPTER, "StartDiscovery", NULL)) return FALSE;
        g_usleep(8 * G_USEC_PER_SEC);
        if (!change(HCI, ADAPTER, "StopDiscovery", NULL)) return FALSE;
    } else {
        g_autofree char *address = g_ascii_strup(arg, -1);
        g_autofree char *path = g_strconcat(HCI "/dev_", g_strdelimit(address, ":", '_'), NULL);
        g_autoptr(GVariant) props = device(objects, path);
        if (!props) return FALSE;
        if (g_str_equal(op, "route")) return flag(props, "Connected") && wait_audio(path);
        if (g_str_equal(op, "kind")) {
            puts(audio_sink(props) ? "audio" : "input");
            return TRUE;
        }
        if (!operate(op, path, props)) return FALSE;
        g_autoptr(GVariant) after = snapshot(&powered);
        if (!after) return FALSE;
        g_autoptr(GVariant) updated = device(after, path);
        if (g_str_equal(op, "forget")) {
            if (updated &&
                (flag(updated, "Paired") || flag(updated, "Trusted") || flag(updated, "Connected")))
                return FALSE;
        } else if (g_str_equal(op, "disconnect")) {
            if (updated && flag(updated, "Connected")) return FALSE;
        } else if (!updated || !flag(updated, "Paired") || !flag(updated, "Trusted") ||
                   !flag(updated, "Connected"))
            return FALSE;
        list(after, powered, FALSE);
        return TRUE;
    }
    g_autoptr(GVariant) after = snapshot(&powered);
    if (!after || !powered) return FALSE;
    list(after, powered, FALSE);
    return TRUE;
}

int main(int argc, char **argv) {
    const char *op = argc > 1 ? argv[1] : "";
    const char *arg = argc == 3 ? argv[2] : NULL;
    if (!(argc == 2 &&
          (g_str_equal(op, "powered") || g_str_equal(op, "status") || g_str_equal(op, "menu") ||
           g_str_equal(op, "scan") || g_str_equal(op, "wait-audio"))) &&
        !(arg && g_str_equal(op, "power") && (g_str_equal(arg, "true") || g_str_equal(arg, "false"))) &&
        !(valid_address(arg) &&
          (g_str_equal(op, "pair") || g_str_equal(op, "connect") || g_str_equal(op, "disconnect") ||
           g_str_equal(op, "forget") || g_str_equal(op, "kind") || g_str_equal(op, "resume") ||
           g_str_equal(op, "route")))) {
        fputs("Invalid Bluetooth request\n", stderr);
        return 2;
    }
    bus = g_bus_get_sync(G_BUS_TYPE_SYSTEM, NULL, &error);
    if (bus && run(op, arg)) return 0;
    fprintf(stderr, "Bluetooth %s: %s\n", op,
            error ? error->message : "device unavailable or change not confirmed");
    return 1;
}
