// Executed by the system JavaScript for Automation runtime only on opt-in.
function run(argv) {
    const previous = argv[0];
    const command = argv[1];
    const ids = argv.slice(2);
    const i = ids.indexOf(previous);
    if (i > 0) ids.unshift(ids.splice(i, 1)[0]);
    let paused = null;
    for (const id of ids) {
        if (id !== "com.apple.Music" && id !== "com.spotify.client") continue;
        try {
            const player = Application(id);
            if (!player.running()) continue;
            if (id === previous) {
                if (command === "toggle") player.playpause();
                if (command === "next") player.nextTrack();
                if (command === "prev") player.previousTrack();
                if (command.indexOf("seek:") === 0) {
                    const seconds = Number(command.slice(5));
                    if (Number.isFinite(seconds) && seconds >= 0) player.playerPosition = seconds;
                }
            }
            const state = player.playerState();
            if (state !== "playing" && state !== "paused") continue;
            const track = player.currentTrack;
            const ms = n => Number.isFinite(n) ? Math.max(0, Math.round(n)) : 0;
            const item = {
                bundle: id, title: track.name() || "", artist: track.artist() || "",
                duration: ms(track.duration() * (id === "com.apple.Music" ? 1000 : 1)),
                pos: ms(player.playerPosition() * 1000), playing: state === "playing"
            };
            if (!item.title.trim()) continue;
            if (item.playing) return JSON.stringify(item);
            if (!paused) paused = item;
        } catch (_) {
            // Automation permission denied, player exited or no track loaded.
        }
    }
    return JSON.stringify(paused);
}
