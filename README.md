<div align="center">

# LiCloud

**YouTube Music and SoundCloud in one native desktop app. Rust and GPUI, ad-free, no Electron.**

<p align="center">
  <img alt="License" src="https://img.shields.io/github/license/sleepdeprivediris/LiCloud?style=for-the-badge&color=1881cc">
  <a href="https://github.com/SimoHypers/limusic"><img alt="Based on Limusic" src="https://img.shields.io/badge/BASED_ON-Limusic-a4c400?style=for-the-badge"></a>
  <img alt="Linux" src="https://img.shields.io/badge/Linux-FCC624?style=for-the-badge&logo=linux&logoColor=black">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white">
</p>

LiCloud is a fork of [**Limusic**](https://github.com/SimoHypers/limusic) by
[SimoHypers](https://github.com/SimoHypers) that adds SoundCloud next to YouTube Music. Search
both at once, play from both, and keep both libraries in one place.

</div>

> [!NOTE]
> LiCloud is an unofficial fork, not a Limusic release. Please report problems with LiCloud
> [here](https://github.com/sleepdeprivediris/LiCloud/issues), not to the Limusic project. In the
> app, a few places still say "Limusic" while the rename is under way.

---

## Credit where it's due

Almost everything in LiCloud is Limusic: the YouTube Music client, the player, lyrics, karaoke,
Listen Together, scrobbling, the whole interface. That is the work of
[SimoHypers](https://github.com/SimoHypers) and the
[Limusic contributors](https://github.com/SimoHypers/limusic/graphs/contributors), and Limusic
itself started from the playback engine behind
[Metrolist](https://github.com/mostafaalagamy/Metrolist).

If you like what you see, go give [Limusic](https://github.com/SimoHypers/limusic) a star, join
its [Discord](https://discord.gg/jWWydPV3FF), or
[support SimoHypers on Ko-fi](https://ko-fi.com/simohypers). LiCloud only adds the SoundCloud part
on top.

---

## What LiCloud adds

**Search and play**

- One search, both platforms: SoundCloud songs are woven into the Songs results, and keep
  loading as you scroll
- A song that's on both shows up once. **Settings ▸ Playback ▸ Prefer SoundCloud** picks which
  version you get
- An orange SoundCloud mark on every SoundCloud song
- Paste a SoundCloud link into the search bar to open the full song
- SoundCloud and YouTube songs mix freely in the queue and in playlists made in the app

**Your SoundCloud library**, merged into the one you already have:

- Your SoundCloud likes in **Liked Music**
- Your own and liked SoundCloud playlists with your playlists, and albums with your albums
- The artists you follow on SoundCloud with your artists
- Your uploads in **Uploads**
- Your SoundCloud listening history in **History**, in the same day groups

**Signing in**

- **Account menu ▸ Add SoundCloud account** picks up your SoundCloud login from Firefox or a
  browser built on it (Floorp, LibreWolf, Zen, Waterfox), as long as you're signed in to
  soundcloud.com there
- No browser login to find? Paste your token instead (see below)
- The menu shows your SoundCloud account, and **Sign out of SoundCloud** sits right under it

**Listening together**

- SoundCloud songs play in Listen Together rooms for everyone who uses LiCloud. LiCloud warns
  you when you play one in a room, because people on regular Limusic won't hear it

---

## How the SoundCloud login works

LiCloud uses your own SoundCloud login, the `oauth_token` cookie soundcloud.com sets when you
sign in. **Add SoundCloud account** reads it from your browser's cookie file: it copies the file
first (a running browser keeps it locked) and never changes your browser's own copy.

To paste it by hand instead: open soundcloud.com while signed in, open the developer tools
(`F12`), find the `oauth_token` cookie under **Storage** (Firefox) or **Application** (Chromium),
and paste its value into **Paste a SoundCloud token instead** in the account menu. LiCloud checks
the token with SoundCloud before saving it and tells you which account it belongs to.

**Treat the token like a password.** Anyone who has it is signed in to your SoundCloud account.
LiCloud keeps it on your computer only, never writes it to its logs, and leaves it out of
backups. Never paste it into a chat, an issue or a commit.

---

## Limitations

- **Likes open soundcloud.com.** SoundCloud's bot protection refuses likes sent from apps like
  LiCloud. When you like a SoundCloud song, it opens on soundcloud.com so you can like it there
  with one click. LiCloud doesn't try to get around that protection.
- **SoundCloud playlists are read-only** here. Make and edit them on soundcloud.com.
- **Likes made on soundcloud.com** can take up to five minutes to show up in Liked Music.
- **SoundCloud artists** open as a list of their tracks rather than a full artist page.
- **Most library tabs still need you signed in to YouTube.**
- LiCloud reads SoundCloud the way soundcloud.com does, not through a registered API app, so a
  change on SoundCloud's side can break something until LiCloud catches up.

---

## Building from source

LiCloud builds exactly like Limusic:

```bash
cargo build -p limusic-login    # the sign-in window
cd native && cargo run          # the app
```

What to install first is in [native/README.md](native/README.md#build-it-yourself). Only one copy
can run at a time, so close any installed Limusic first.

There are no LiCloud release builds yet.

---

## Everything else

Lyrics, karaoke, the equalizer, scrobbling, Discord Rich Presence, Listen Together, themes,
shortcuts: all of it works as it does in Limusic, and
[Limusic's README](https://github.com/SimoHypers/limusic#readme) explains it best.

Translations happen on [Limusic's Weblate](https://hosted.weblate.org/engage/limusic/). LiCloud's
own new text is in English for now.

---

## Disclaimer

LiCloud is not affiliated with, funded, authorized or endorsed by SoundCloud, YouTube, Google LLC,
or any of their affiliates, and it is not an official part of the Limusic project.

All trademarks, service marks, and intellectual property rights referenced in this project belong
to their respective owners.

---

## License

[GPL-3.0](LICENSE), the same as Limusic.

LiCloud talks to SoundCloud with [rsoundcloud](https://github.com/barthofu/rsoundcloud) by
Bartholomé Gili (MIT). Karaoke uses models from
[Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) by Anjok07 and aufr33
(MIT) and, on Windows, ONNX Runtime and DirectML from Microsoft. The equalizer's headphone
corrections come from [AutoEq](https://github.com/jaakkopasanen/AutoEq) by Jaakko Pasanen (MIT).
See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
