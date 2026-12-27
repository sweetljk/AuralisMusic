"""A local D-Bus test player. No files, audio devices or network access."""
import dbus
import dbus.service
import dbus.mainloop.glib
from gi.repository import GLib

PLAYER = "org.mpris.MediaPlayer2.Player"
PATH = "/org/mpris/MediaPlayer2"
TRACK = dbus.ObjectPath(PATH + "/Track/1")


class Fixture(dbus.service.Object):
    playing = True
    position = 2400000
    title = "本地测试"

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        assert interface == PLAYER
        return {
            "PlaybackStatus": "Playing" if self.playing else "Paused",
            "Position": dbus.Int64(self.position),
            "Rate": dbus.Double(1.0),
            "Metadata": dbus.Dictionary({
                "xesam:title": self.title,
                "xesam:artist": dbus.Array(["Test", "Artist"], signature="s"),
                "mpris:length": dbus.Int64(24000000),
                "mpris:trackid": TRACK,
            }, signature="sv"),
        }

    @dbus.service.method(PLAYER)
    def PlayPause(self):
        self.playing = not self.playing

    @dbus.service.method(PLAYER)
    def Next(self):
        self.title = "下一首"

    @dbus.service.method(PLAYER)
    def Previous(self):
        self.title = "本地测试"

    @dbus.service.method(PLAYER, in_signature="ox")
    def SetPosition(self, track, position):
        assert track == TRACK
        self.position = int(position)


if __name__ == "__main__":
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName("org.mpris.MediaPlayer2.AuralisTest", bus)
    fixture = Fixture(bus, PATH)
    print("ready", flush=True)
    GLib.MainLoop().run()
