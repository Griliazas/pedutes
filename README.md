# CTFai (pedutes)

ctf forumas:
Svečiai skaito įrašus ir kuria paskyras.
Nariai dalijasi rekomendacijomis (trumpais postais be formatavimo), rašo pilnus write-ups (su formatavimu), balsuoja ir komentuoja.
Moderatoriai (admin) gali timeoutint arba baninti naudotojus, redaguoti kiekvieną įrašą, nuimti timeouts.

Praktinis darbas II, VU KnF ISKS

## Komanda

GJ ir IJ

Kontaktas: contact@ctfai.lt

## Problema ir naudotojai

CTF žaidėjams mūsų universitete trūksta vienos vietos, kur galima greitai pasidalinti naudingu šaltiniu ar įrankiu ir kur lieka išsamūs užduočių sprendimai.
CTF žaidėjai taip pat visiškai apleidžia writeups CTF turnyruose (pagal mūsų patirtį)

Tikslinė auditorija yra studentai ir CTF komandų nariai.


## Technologijos

| Dalis | Pasirinkimas |
|---|---|
| Kalba | Rust (edition 2024), kūrimui naudota rustc 1.97 |
| Web karkasas | axum 0.8 su tokio |
| Duombazė | SQLite per sqlx 0.9 (viena failinė DB, sukuriama automatiškai) |
| Slaptažodžiai | argon2 0.5 (Argon2 su salt) |
| Slapukai | axum-extra 0.12 (`cookie`) |
| Statiniai failai | tower-http 0.7 (`ServeDir`) |
| Sąsaja | HTML šablonai su `{{...}}` vietos žymomis jungti su rust, vienas CSS failas, vienas JS failas |

Priklausomybės ir versijos surašytos `Cargo.toml` bei `Cargo.lock`.

## Struktūra

```
src/main.rs            programos įėjimas
server/pages.rs        HTML puslapių atvaizdavimas
server/posts.rs        rekomendacijų CRUD, balsai, komentarai
server/writeup.rs      write-up CRUD, paieška, balsai, komentarai
server/user.rs         registracija, prisijungimas, sesijos, nustatymai, CSRF
server/admin.rs        moderavimas
server/report.rs       ataskaita ir taškų skaičiavimas
server/leaderboard.rs  populiariausių įrašų sąrašas
server/ratelimit.rs    apsauga nuo spam
server/security.rs     saugumo antraštės
static/                HTML puslapiai, styles.css, script.js
res/                   kačių nuotraukos, icon ir avatarai
```

## Diegimas ir paleidimas lokaliai

Reikia įdiegto Rust (https://rustup.rs) ir interneto ryšio pirmam `cargo` paketų atsisiuntimui.

```bash
cd pedutes-main
cargo run
```

Atidaryti http://127.0.0.1:3000.

Serveris turi būt paleistas iš projekto aplanko, kuriame yra `static/` ir `res/`. Kitaip galima nurodyti `APP_DIR`.

### Konfigūracija

| Kintamasis | Numatyta | Paskirtis |
|---|---|---|
| `HOST` | `127.0.0.1` | Adresas (`0.0.0.0` Docker ar hostingui) |
| `PORT` | `3000` | Prievadas |
| `DATABASE_PATH` | `forum.db` | SQLite failo kelias |
| `APP_DIR` | dabartinis aplankas | Aplankas, kuriame yra `static/` ir `res/` |
| `ADMIN_USERNAMES` | nėra | Kableliu atskirti vartotojai, kuriems paleidžiant suteikiama `admin` rolė |
| `COOKIE_SECURE` | `true` | **Lokaliai per HTTP nustatyti `false`**, kitaip naršyklė nepriims sesijos slapuko |
| `TRUST_PROXY` | `false` | `true` tik už patikimo proxy (naudojamas `X-Forwarded-For` IP rate limit'ui) |

Windows PowerShell:

```powershell
$env:COOKIE_SECURE="false"; $env:ADMIN_USERNAMES="demo_admin"; cargo run
```

Linux / macOS:

```bash
COOKIE_SECURE=false ADMIN_USERNAMES=demo_admin cargo run
```

### Duombazė

Lentelės sukuriamos automatiškai pirmo paleidimo metu (`src/main.rs`), norint resettint duombazę reikia ištrinti jos failą.

Lentelės: `users`, `sessions`, `posts`, `comments`, `votes`, `writeups`, `writeup_comments`, `writeup_votes`.
Ryšiai yra vienas su daugeliu, o išoriniai raktai naudoja `ON DELETE CASCADE`. Balsų lentelės turi sudėtinį pirminį raktą `(įrašas, naudotojas)`, todėl vienas naudotojas gali balsuoti tik kartą.

## Funkcijos ir prieigos lygiai

| Sritis | Svečias | Narys | Administratorius |
|---|:-:|:-:|:-:|
| Skaityti įrašus, write-up'us, ataskaitą, leaderboard | taip | taip | taip |
| Ieškoti ir filtruoti write-up'us | taip | taip | taip |
| Kurti įrašus ir write-up'us, komentuoti, balsuoti | ne | taip | taip |
| Redaguoti ir šalinti savo turinį | ne | taip | taip |
| Redaguoti ir šalinti svetimą turinį | ne | ne | taip |
| Keisti vardą, slaptažodį, avatarą, trinti paskyrą | ne | taip | taip |
| Timeout, ban, unban | ne | ne | taip |

Funkcijos:
- **CRUD**: rekomendacijos ir write-up'ai turi visas operacijas, trynimas reikalauja patvirtinimo. Komentarai tik pridedami ir skaitomi, o balsai pridedami, keičiami ir atšaukiami pakartotiniu paspaudimu.
- **Paieška**: write-up paieška pagal tekstą, kategoriją ir minimalų balų skaičių, su rikiavimu.
- **Skaičiavimas**: `/report` rodo Aura score `Aura = (Write-up'ai × 10) + (Rekomendacijos × 5) + gauti grynieji balsai`, bendrą statistiką, vidutinį write-up balą ir kategorijų suvestinę. Puslapis pritaikytas spausdinimui (mygtukas „Print“ ir `@media print`).
- **Slapukai**: `session_id` (prisijungimas, galioja 1 dieną, `HttpOnly`, `SameSite=Lax`, `Secure` pagal aplinką) ir `pref_sort` (įsimenamas rikiavimas `newest` arba `top`, galioja 30 dienų, slaptų duomenų nelaiko).
- **Balsai ir komentarai be perkrovimo** per `fetch` (`static/script.js`).

## Saugumo priemonės

| Grėsmė | Priemonė | Kur |
|---|---|---|
| SQL injection | Parametrizuotos užklausos (`.bind`) | visi `server/*.rs` |
| XSS | Išvesties koduotė `escape_html` | `pages.rs`, `posts.rs`, `writeup.rs`, `leaderboard.rs` |
| CSRF | Atsitiktinis sesijos žetonas kiekvienoje POST formoje | `user::valid_csrf` |
| Slaptažodžių saugojimas | Argon2 su atsitiktine druska | `user.rs` |
| Sesijos fiksavimas | Naujas sesijos ID kiekvieno prisijungimo metu, senos sesijos trinamos | `user.rs` |
| Neleistina prieiga | Serverio pusės autorizavimas (savininkas arba admin) | `can_manage`, `admin.rs` |
| Brute force ir spamas | Login 10 per 5 min, register 5 per valandą, postas kas 60 s, komentaras kas 15 s | `ratelimit.rs` |
| Bloga įvestis | Ilgių ir reikšmių validacija serveryje (pvz. tagas tik iš sąrašo, balsas tik ±1) | `posts.rs`, `writeup.rs`, `user.rs` |
| Moderavimas | Timeout ir ban | `admin.rs` |

## Žinomi apribojimai

- Komentarų redaguoti ar šalinti negalima. Taip pasirinkta dėl paprastumo.
- Rate limit ir cooldown skaitikliai laikomi atmintyje ir perkrovus serverį nusinulina, tačiau kadangi cooldownai trumpi neturėtų kilti didelės problemos.
- Klaidos rodomos kaip pranešimai viršuje, o ne prie kiekvieno lauko atskirai.
- Failų įkėlimo funkcijos nėra.
- Programa kol kas neturi automatizuotų testų, tik rankinį testų planą.

## Trečiųjų šalių ištekliai

- Boxicons 3.0.8 (ikonos, CDN): https://boxicons.com
- Google Fonts, šriftas VT323 (CDN): https://fonts.google.com/specimen/VT323
- Rust paketai: `axum`, `tokio`, `sqlx`, `argon2`, `rand_core`, `serde`, `tower-http`, `axum-extra` (licencijos nurodytos jų repozitorijose)
- Nuotraukos `res/` aplanke
- Icons kurti naudojant Boxicons .svg failus ir MS Paint

## Dirbtinio intelekto pagalbos deklaracija

Dirbtinio intelekto asistentas (Claude) buvo naudotas šioms užduotims: projekto vertinimui pagal PD2 reikalavimus, svetainės saugumo auditui, galutiniam kokybės testavimui, readme karkaso generavimui (pagelbėti su kategorijomis ir reikiamais punktais, ne pačiu turiniu).

Visi pakeitimai buvo peržiūrėti, išbandyti ir yra komandos paaiškinami.


2026 GJ & IJ