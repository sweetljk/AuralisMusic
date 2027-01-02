// Run with Node. No music service, Apple events or real account required.
"use strict";
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const path = require("node:path");
const script = fs.readFileSync(path.resolve(__dirname, "../../src/system_media/macos.js"), "utf8");
const music = "com.apple.Music";
const spotify = "com.spotify.client";
const actions = [];
const players = new Map();
const context = vm.createContext({
    Application(id) {
        assert.ok(players.has(id));
        return players.get(id);
    },
});
vm.runInContext(script, context);
const read = (previous, action, ...ids) => JSON.parse(context.run([previous, action, ...ids]));

function fake(id, initial, title, duration) {
    let state = initial;
    let position = 2.5;
    const p = {
        running: () => true,
        playerState: () => state,
        currentTrack: {name: () => title, artist: () => "Offline fixture", duration: () => duration},
        get playerPosition() { return () => position; },
        set playerPosition(value) { position = value; actions.push([id, value]); },
        playpause() {
            state = state === "playing" ? "paused" : "playing";
            actions.push([id, "toggle"]);
        },
        nextTrack() { actions.push([id, "next"]); },
        previousTrack() { actions.push([id, "prev"]); },
    };
    players.set(id, p);
    return p;
}

const local = fake(music, "paused", "中文测试 \"A\"", 125.5);
const remote = fake(spotify, "playing", "B", 125500);
assert.equal(read("", "read", music).title, '中文测试 "A"');
assert.equal(read("", "read", music).duration, 125500);
assert.equal(read("", "read", music, spotify).bundle, spotify);
assert.equal(read("", "read", spotify).duration, 125500);
assert.equal(read("", "read", spotify).pos, 2500);
assert.equal(read(spotify, "seek:12.345", music, spotify).pos, 12345);
assert.equal(read(spotify, "seek:-1", spotify).pos, 12345);
read(spotify, "next", music); // A disappearing player must never redirect commands.
read(spotify, "next", music, spotify);
read(spotify, "prev", spotify);
assert.equal(read(spotify, "toggle", music, spotify).playing, false);
assert.deepEqual(actions, [[spotify, 12.345], [spotify, "next"], [spotify, "prev"], [spotify, "toggle"]]);
local.playerState = () => { throw new Error("Automation permission denied"); };
assert.equal(read("", "read", music, spotify).bundle, spotify);
remote.running = () => false;
assert.equal(read("", "read", music, spotify), null);
assert.equal(read("", "read", "unknown.bundle"), null);
console.log("PASS media metadata, time units, active player, targeted commands and denied permissions");
