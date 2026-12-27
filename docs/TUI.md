# Harbor v terminálu (0.7.0)

`harbor-tui` nepotřebuje grafické prostředí. Spusťte ho v interaktivním
terminálu UTF-8 o velikosti alespoň **56 × 16**. Pro více údajů vedle sebe
zvolte 80 × 24 nebo 120 × 35. Při rozměru pod minimem se zobrazí
výzva ke zvětšení. Přes SSH požádejte o PTY pomocí
`-t`. Program, profily i případný Unix socket musí být na stroji, kde TUI běží.

```bash
cargo run --locked -p harbor-tui -- --demo
harbor-tui --colors=16 --ascii
ssh -t test-server harbor-tui
```

První příkaz se spouští z repozitáře; další předpokládají nainstalovaný program.
`--demo` otevře simulaci. Bez něj začínáte na obrazovce *Profily* bez připojení.
Pro práci se skutečnými ukázkovými daty použijte [vývojovou MariaDB](../README.md#vývojová-mariadb-bez-tcp)
a profil *Harbor Demo*, nikoli `--demo`.

## Všech 14 obrazovek

Mimo dialogy přejdete číslicemi na prvních deset obrazovek. `]` přejde na
další, `[` na předchozí; za poslední následuje první a naopak. Z obrazovky
*Server* tak stačí stisknout `[` pro *Porovnání*. Libovolnou stránku lze vybrat
i z nabídky `F10`. Nejdřív uvádí akce aktuální stránky, pak ostatní možnosti.

| Klávesa nebo postup | Obrazovka | Co na ní najdete |
| --- | --- | --- |
| `1` | Server | ↑/↓ vyberou incident, `Enter` otevře diagnostiku. `Tab` přepne do podrobností a omezení měření, ↑/↓ posouvají text. |
| `2` | Databáze | `s` řazení, `t` systémové databáze, detail tabulky a údržba |
| `3` | Účty | V nabídce *Uživatelé*; `u` oprávnění, `n` nový účet |
| `4` | Spojení | `a` aktivní, `d` dlouhé (≥ 30 s), `z` transakce a zámky. `b` sleduje pouze vazbu vybrané čekající relace na jejího blokátora. |
| `5` | Proměnné | `k` klíčové, `m` změněné, `e` změna do restartu (`SET GLOBAL`) |
| `6` | Doktor | Nálezy a nedostupné kontroly, `h` skrýt či zobrazit informační zprávy |
| `7` | Služba | Stav systemd a logy při povoleném přístupu k hostiteli, `l` úroveň a `j` zdroj logu |
| `8` | Zálohy | Přijaté i běžící úlohy, `n` nová záloha, `o` ověření, `p` kontrola obnovy bez zápisu |
| `9` nebo `F3` | Profily | Výběr, změna a test připojení, `n` nový profil |
| `0` | Nastavení | Motiv, barvy, rámečky, interval obnovy, běžící verze a kontrola vydání na GitHubu. Novější verze se nainstaluje jen po potvrzení, a jen když existuje balíček DEB nebo RPM. |
| `v` | Výkon | `s` řazení podle času, průměru, počtu či řádků, `e` EXPLAIN |
| `r` | Replikace | Repliky, Galera a binární logy. `Enter` na incidentu replikace v přehledu otevře příslušný kanál. |
| `F2` | Konzole | `Ctrl+P` / `Ctrl+N` historie relace v poli SQL, `F6` zrušení dotazu, `c` export CSV |
| `=` | Porovnání | `n` spustit porovnání proměnných, účtů a schémat dvou serverů, `c` export CSV |

## Klávesnice a formuláře

| Klávesa | Akce |
| --- | --- |
| F1 / ? | Nápověda; zavře ji Esc, Enter nebo znovu F1. |
| F3 | Připojení a přepínání profilů. |
| F4 | Zprávy, chyby a výstup poslední změny. |
| F5 | Obnovení dat stránky; nespustí znovu SQL z konzole. |
| `:` / F10 / F9 / Alt+M | Nabídka akcí. Hledejte podle více slov i bez diakritiky, např. `zaloha overit`. Ctrl+M je v terminálu Enter. |
| `/` | Živý filtr seznamu (mimo Server a Nastavení). Enter ponechá filtr, Esc vrátí původní. |
| Ctrl+U / `x` | Vymazání vstupu při psaní / zrušení filtrů v seznamu. |
| Tab / Shift+Tab | Přechod mezi ovládacími prvky nebo panely. |
| ↑ / ↓ / PageUp / PageDown | Pohyb v nabídce, tabulce nebo dlouhém textu. |
| Home / End | Skok na začátek nebo konec seznamu. |
| ← / → | Vodorovný posuv širokého seznamu. |
| Enter | Otevření detailu nebo aktivace vybraného prvku. |
| Esc | Zavření nabídky nebo detailu, odložení běžného formuláře, mimo dialogy návrat na Server. |
| Ctrl+C / Konec | Ukončení programu. Pro odpojení bez ukončení použijte F10 → Odpojit. |

Od přijetí úlohy na *Zálohách* až do jejího dokončení TUI odmítne `Ctrl+C`
i *Konec*, a to i během spouštění úlohy. Zkontrolujte stav na `8`. Po dokončení
všech úloh požádejte o ukončení znovu.

- **Připojení:** na *Profilech* vyberte řádek a stiskněte `Enter`, případně
  `F10` → *Nový profil*. Neprázdná absolutní cesta v poli *Unix socket* má
  přednost před TCP. Pro TCP ponechte TLS `VERIFY`; `INSECURE_TEST_ONLY` vypíná
  šifrování. Nevyžadujete-li správu systému, ponechte přístup k serveru `NONE`.
  Přes `Tab` nebo šipky přejděte na *Uložit*, *Test* nebo *Připojit* a stiskněte
  `Enter`. Ze začátku formuláře se na *Připojit* dostanete také `Shift+Tab`.
- **Rozpracovaný formulář:** po `Esc` jej znovu otevře `F10` → *Rozpracovaný
  formulář*. Jde o jediný odložený formulář v paměti, ne trvalé uložení.
- **Detail tabulky:** `2`, výběr databáze, `Enter`, po načtení `Tab`, výběr
  tabulky šipkami nebo přes `/`, `Enter`. V detailu posouvejte text pomocí ↑/↓ nebo
  PageUp/PageDown. `Esc` zavře detail.
- **Export SQL:** filtr omezuje jen zobrazení. Klávesa `c` uloží celý načtený
  výsledek včetně skrytých řádků, nikoli jen filtrovaný výběr. Před sdílením
  CSV zkontrolujte obsah. Konzole načte nejvýše 1 000 řádků.
- **Oprávnění:** `3`, výběr účtu, `Enter`, po načtení `F10` → *Účet: upravit
  oprávnění*. Na řádku rozsahu ←/→ střídají existující rozsahy. Na řádku
  oprávnění mezerník nebo `Enter` přepne zaškrtnutí.
- **Incidenty a obnova:** [nácvik blokace](OPERATIONS.md#aplikace-čeká-na-zápis)
  lze projít v simulaci. Pro [kontrolu cíle](OPERATIONS.md#kontrola-před-obnovou)
  je nutné skutečné připojení. Na *Zálohách* vyberte archiv, stiskněte `p`
  a ověřte zdroj i cíl: v obou polích je původně název první databáze z archivu.
  K vlastní obnově přejdete přes `F10` → *Záloha: obnovit vybranou*.
- **Potvrzení:** výchozí volbou je zrušení. Zkontrolujte cíl a náhled změny (↑/↓),
  případně přesně opište vyžádaný název. `Tab` nebo ←/→ přepíná volbu,
  `Enter` ji provede. `Esc` zruší potvrzení. Při neaktuálním snímku nebo
  změně cíle `KILL` zavřete neplatné potvrzení, obnovte data a znovu vyberte
  relaci podle ID, uživatele a stavu. Pořadí řádků se může změnit.

## Vzhled a provoz

V *Nastavení* vyberte řádek a `Enter` přepínejte hodnotu. Řádek *Běžící verze*
a *Aktualizace* načte nejnovější vydání `github.com/tondakrap-cmd/harbor`
(koncepty se přeskočí). Je-li vydání vyšší, Harbor nabídne instalaci
odpovídajícího balíčku; bez balíčku to řekne. Instalace nikdy neproběhne sama.
Motivy jsou
**Turbo Classic** (výchozí), Original, Terra, Clarity a Nocturne. Volba
`--ascii` mění rámečky, ne kódování češtiny. `--colors=16`, `--colors=mono`
a `--colors=truecolor` přepíší při spuštění nastavení barev. Režim `auto`
volí při přítomnosti `NO_COLOR` monochromatické zobrazení, jinak při
`COLORTERM=truecolor` nebo `COLORTERM=24bit` plné barvy, jinak 16 barev.

Bez TTY na vstupu i výstupu interaktivní režim ohlásí chybu. Příkazy záloh,
`--help` a `--version` fungují i bez TTY. Při běžném ukončení, panice a obsluze
SIGINT, SIGTERM nebo SIGHUP se klient pokusí obnovit režim terminálu,
původní obrazovku a kurzor. Po SIGKILL to nelze zaručit.

[Ovládání v kódu](../crates/harbor-tui/src/ui.rs) · [Kontroly v PTY a limity SSH/tmux](VALIDATION.md)
