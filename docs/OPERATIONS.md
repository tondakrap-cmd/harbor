# Harbor ve službě: od hlášení k ověřenému zásahu

Pro pracovní verzi po 0.6.1. Než použijete nové příkazy, ověřte v
`harbor-tui --help`, že sestavení nabízí `inspect` a `restore --dry-run`.
Samotné číslo verze je zatím nerozliší.

[Připojení](#převzetí-směny) · [Zámky](#aplikace-čeká-na-zápis) ·
[Další incidenty](#když-nejde-jen-o-zámky) · [Záloha](#záloha-na-konci-směny) ·
[Obnova](#kontrola-před-obnovou) · [Havárie](#havarijní-postup)

## Převzetí směny

1. **Potvrďte cíl.** V obou klientech otevře `F3` profily. Zkontrolujte
   prostředí, jméno hostitele a port nebo absolutní cestu k socketu, účet a roli
   uzlu v topologii. Výběr profilu ještě neznamená připojení. `--demo` je
   simulace; [Harbor Demo](../README.md#vývojová-mariadb-bez-tcp) je skutečný
   lokální server určený ke cvičení.
2. **Začněte čtením.** Použijte účet s nezbytnými právy, profil *Jen pro čtení*
   a vypnutou správu hostitele. Pro TCP ponechte ověření identity serveru.
   Při chybě ověřte jméno v certifikátu a CA, nevypínejte TLS. Otestujte
   připojení a teprve potom se připojte. V SQL konzoli lze ověřit identitu:

   ```sql
   SELECT @@hostname, @@port, @@server_id, @@global.read_only, CURRENT_USER(), VERSION();
   ```

   `read_only` na serveru není totéž co příznak profilu a sám neurčuje, zda
   jste na správném primáru. Výsledek porovnejte s evidencí infrastruktury.
3. **Ověřte aktuálnost.** Na přehledu obnovte data (`F5`) a počkejte alespoň
   na dva srovnatelné snímky. Přečtěte omezení měření. Bez `PROCESS` nemusíte
   vidět cizí relace ani transakce, bez práv pro dohled nad replikací chybí
   kanály. Prázdný seznam incidentů neznamená, že všechny kontroly prošly.
   U neaktuálních dat nejdřív obnovte spojení. Na časové ose si poznamenejte
   začátek potíží, změny aplikace a první příznaky.

## Aplikace čeká na zápis

**Příklad:** požadavky se hromadí, ale QPS neroste. V desktopu otevřete na
přehledu *Provozní události* a odkaz pod nálezem. V TUI na *Serveru* (`1`)
vyberte incident šipkami, `Tab` zobrazí podrobnosti, `Enter` otevře související
obrazovku. Přechod podle čísla relace sám nic neukončí.

> **Zkuste nejprve v `harbor-tui --demo`.** Otevřete *Čekání na zámek*.
> `UPDATE` v relaci `#1871` čeká na `#1842`: relace účtu `commerce_app` spí, ale
> drží zámek. Dlouhý analytický dotaz `#1900` není příčinou čekání. V zámcích
> vyberte čekající `#1871` a klávesou `b` přejděte na blokující spojení.
> **Jen v simulaci** po kontrole výběru
> `#1842` vyzkoušejte `F10` → *Spojení: ukončit celé spojení* a potvrďte.
> Po obnově přehledu už `#1871` nečeká. Nepoužívejte pro tento nácvik skutečný
> profil *Harbor Demo*. V provozu postupujte následovně:

1. Na stránce *Aktivní spojení → Transakce a zámky* (v TUI přímo ze *Serveru*
   klávesou `z`) zkontrolujte, **kdo čeká a kdo drží zámek**. Projděte vazby
   od čekajícího ke kořeni.
   Desktop nabízí *Otevřít blokující*, v TUI vyberte čekající relaci a použijte
   `b`. Vždy zkontrolujte dvojici ID.
   Obnovte detail a porovnejte ID, účet, databázi, stav, stáří transakce
   a počet změněných řádků. Čekající dotaz nemusí být příčinou problému.
2. Je-li držitel ve stavu `Sleep` s otevřenou transakcí, požádejte vlastníka
   o `COMMIT` nebo `ROLLBACK` **v původní relaci**. Konzole Harboru spouští
   příkazy na vlastních spojeních. U pojmenovaného zámku `GET_LOCK` samotný
   `COMMIT` nepomůže; ověřte vlastníka pomocí `IS_USED_LOCK` se známým názvem.
   O uvolnění přes `RELEASE_LOCK` požádejte vlastníka dané relace.
3. Není-li blokátor vidět, obnovte měření a ověřte oprávnění. Zámek mohl
   mezitím zaniknout. Čekání na metadata prověřte proti souběžnému DDL.
   Při hlášení o deadlocku už mohl server jednu transakci vrátit zpět;
   zkontrolujte poslední záznam v `SHOW ENGINE INNODB STATUS` a pořadí zápisů.
4. **Zásah jen po schválení.** *Ukončit dotaz* zastaví příkaz, nikoli celou
   transakci. *Ukončit spojení* odpojí klienta a může vyvolat dlouhý rollback.
   Než změnu potvrdíte, znovu ověřte cíl a dopad na aplikaci. Jestli relace
   zmizela nebo se změnila, zastavte se. Staré číslo není doklad totožnosti.
5. Po zásahu ověřte další snímek zámků, počet čekajících i odezvu aplikace.
   Zmizel-li pouze jeden čekající dotaz, ale fronta roste, problém trvá.

## Když nejde jen o zámky

| Signál v přehledu | Další krok |
| --- | --- |
| Obsazeno alespoň 85 % spojení, od 95 % kritické | Ve *Spojeních* porovnejte účty a spící relace s limity aplikačních poolů. Při odmítnutých spojeních omezte opakované pokusy klientů; před změnou limitu ověřte paměťovou rezervu. |
| Dotaz běží alespoň 30 s bez zjištěného zámku | Ověřte, zda nejde o plánovanou úlohu. Ve *Výkonu* porovnejte celkový čas s průměrem, četností a čtenými řádky. Před spuštěním `EXPLAIN` zkontrolujte vzorek. |
| Přibývají `Slow_queries` | Srovnejte období s nasazením aplikace a hodnotou `long_query_time`. Přírůstek za minutu není počet právě běžících dotazů nad 30 s. Neresetujte statistiky před zachycením příčiny. |
| Replikace neběží nebo roste zpoždění | V *Replikaci* ověřte kanál, vlákna I/O a SQL, poslední chybu a případné plánované zpoždění. Nepřeskakujte transakce a nemažte binlogy potřebné pro repliky nebo obnovu. |
| Galera není připravená nebo brzdí zápisy | Zkontrolujte kvórum, stav uzlů, synchronizaci a log WSREP. O směrování provozu rozhodujte podle postupu pro daný cluster. |
| Klesla doba běhu nebo chybí spojení | Ověřte restart či výměnu uzlu, stav služby, disk a logy. *Služba a logy* potřebuje samostatně nastavený přístup k hostiteli. Pokud není k dispozici, předejte kontrolu správci stroje. |

Pravidla přehledu popisují aktuální snímek, ne historii incidentů. Pro širší
kontrolu spusťte *Doktora*. Přístup ke statistikám i obsah logů závisí na
konfiguraci serveru a právech účtu.

## Záloha na konci směny

Příklad používá uložené profily `Zdroj` a `Obnova-test` na **různých serverech**
a databázi `shop`. Názvy nahraďte vlastními. Příkazy fungují i přes `harbor`;
ze zdrojů použijte místo `harbor-tui` cestu k sestavenému programu.

```bash
dir="$HOME/zalohy-harbor"
harbor-tui backup --profile Zdroj --databases shop --dir "$dir"
harbor-tui backups --dir "$dir"
```

- Bez `--databases` se vybírají **viditelné uživatelské databáze**. Porovnejte
  seznam s očekáváním. Záloha není obraz disku ani kompletní záloha serveru.
  Výchozí adresář CLI je `$XDG_DATA_HOME/harbor/backups`, jinak
  `~/.local/share/harbor/backups`. Volba adresáře v UI jej nemění.
- Použijte buď `--profile`, nebo `--profile-id`. Pro přihlášení má přednost
  `--password-file SOUBOR`, potom cesta v `HARBOR_PASSWORD_FILE`, následně
  u zapamatovaného hesla Secret Service. V automatické úloze nemusí být
  úložiště odemčené. Hesla nepište do příkazů ani SQL.
- Pro šifrování přidejte `--encrypt-password-file SOUBOR` k `backup` a stejnou
  volbu k `verify` a `restore` včetně kontroly nanečisto. Pro nový archiv zvolte
  alespoň 8 znaků. Oba druhy hesel patří do samostatných běžných souborů UTF-8
  vlastněných uživatelem, nejvýše 64 KiB, bez oprávnění pro ostatní (`chmod 600`).
  Heslo archivu uložte odděleně. AES-256 šifruje SQL, **ne manifest**.
- Nový ZIP se nejprve ověřuje v dočasném souboru. Cílový souborový systém
  musí podporovat pevné odkazy. Čtěte i varování: vynechaný pohled znamená
  neúplnou zálohu i v případě, že se všechny uložené součty shodují.

### Kdy se staré zálohy nemažou

`--keep N` není limit počtu souborů v adresáři. Po úspěchu chrání posledních
`N` záloh stejného profilu, zdroje a výběru. Všechny viditelné databáze
a výslovný seznam jsou různé výběry.

- Jakýkoli rozdíl v seznamu databází, objektů nebo sloupců zastaví promazávání
  dané řady, **dokud v adresáři zůstávají obě varianty**. Platí to i po plánované
  změně schématu. Zpráva *Staré zálohy nesmazány* může doprovázet úspěšný běh.
  Ověřte oprávnění a změny schématu, sledujte volné místo a uchovejte
  ověřenou kopii mimo stroj.
- Pokud Harbor nezjistí `server_uid`, uloží zálohu bez automatického promazání.
  `--keep` nemaže ani starší archivy bez údajů o zdroji, ruční zálohy z desktopu
  a TUI nebo archivy s varováním v manifestu.

### Plánované zálohy

- **Dříve instalované plány systemd nainstalujte znovu.** Aktualizace programu
  sama nedoplní `--profile-pin`, kterým CLI kontroluje uložené připojení.
  Po změně připojení ověřte cíl, znovu se připojte a plán obnovte.
- Zkontrolujte náhled jednotek, absolutní cesty v UTF-8 a dostupnost souborů
  s hesly. Při kolizi názvu plánu s jiným profilem zvolte odlišný název profilu.
- Po plánovaném běhu ověřte návratový kód a skutečnou přítomnost nového
  archivu. Úspěšné zapnutí časovače není důkaz zálohy. CLI vrací `0` při
  úspěchu, `1` při chybě a `2` při chybném použití; přečtěte i případná varování.

## Kontrola před obnovou

Použijte jen důvěryhodný archiv. Nastavte `zip` na skutečnou cestu z výpisu
a před každým dalším krokem vyhodnoťte výsledek předchozího.

```bash
zip="$dir/archiv.zip"
harbor-tui inspect "$zip"
harbor-tui inspect "$zip" --json
harbor-tui verify "$zip"
harbor-tui restore "$zip" --profile Obnova-test --database shop --target shop_kopie --dry-run
```

| Krok | Co kontroluje | Co z výsledku neplyne |
| --- | --- | --- |
| `inspect` nebo `inspect --json` | Manifest: zdroj, čas, databáze, počty, šifrování, `consistent`, `non_transactional`, `warnings`. | Nečte obsah SQL. Počty řádků jsou údaje z manifestu. |
| `verify` | Lokálně všechny položky SQL, jejich strukturu, délku a SHA-256. | Nepotvrzuje původ ani to, že server SQL přijme. |
| `restore --dry-run` | Ověří vybranou položku a připojí se k cíli. Kontroluje název, viditelnou existenci databáze, `read_only` serveru, znakovou sadu, kolaci a `max_allowed_packet`. | Nespouští SQL archivu ani při `--replace`. Nezkouší práva k zápisu, volné místo ani úplnost závislostí. |

V desktopu na *Zálohách* zvolte *Ověřit* a v dialogu obnovy *Zkontrolovat bez
zápisu*. V TUI na `8` odpovídá `o` ověření a `p` kontrole cíle. Zkontrolujte
výsledek úlohy. Profil *Jen pro čtení* dovolí kontrolu, ne vlastní obnovu.
Server s aktivním `@@global.read_only` neprojde ani kontrolou cíle.
Vývojový účet `harbor_dev` nemá práva vytvořit vedle `harbor_demo` další
databázi. Pro skutečnou zkoušku potřebujete odpovídající účet na testovacím cíli.

**Nejdřív proveďte zkušební obnovu na izolovaném stroji.** Ověřte uživatele
`DEFINER`, závislosti a `event_scheduler`: události se mohou spustit. Změna
`--target` nepřepíše výslovné odkazy na původní databázi uvnitř definic.
U netransakčních tabulek nelze zaručit společný časový snímek.

```bash
harbor-tui restore "$zip" --profile Obnova-test --database shop --target shop_kopie
```

Tento krok **zapisuje**. Harbor na konci posílá `COMMIT` i při `autocommit=0`.
Pokud server potvrzení nevrátí, neopakujte obnovu naslepo. Z jiného spojení
ověřte počty řádků a poslední známou objednávku nebo jiný kontrolní záznam.
Zkontrolujte pohledy, rutiny a čtení z aplikace. Změřte dobu obnovy.

Bez `--target` se použije původní název. Před nahrazením pořiďte a ověřte
nezávislou zálohu současného cíle. **`--replace` bez `--dry-run` smaže
existující cíl bez interaktivní otázky.** Obnova s DDL není atomická: ani
zrušení, ani chyba nevrátí původní databázi.

## Havarijní postup

1. Potvrďte dotčený server, rozsah výpadku a čas posledních správných dat.
   Přizvěte vlastníka aplikace. Při pokračujícím poškozování dat podle interního
   postupu zastavte zápisy; neprovádějte automaticky restart ani obnovu.
2. Uchovejte dostupné logy, binlogy a poslední použitelnou zálohu mimo dosah
   retence. Určete přijatelnou ztrátu dat. Harbor sám nepřehrává binlogy
   do zvoleného okamžiku ani neřídí přepnutí primáru.
3. Při obnově postupujte podle [kontroly cíle](#kontrola-před-obnovou). Po chybě
   nebo ztrátě spojení nezkoušejte naslepo stejný zápis znovu. Zjistěte, co
   na serveru skutečně zůstalo. Neúplný cíl nepouštějte do provozu.
4. Provoz vraťte po schválení a kontrole aplikace, replikace, čekání a chyb.
   Další směně předejte čas a časové pásmo, hostitele, příznaky, provedené
   kroky, výsledek a zbývající rizika. Neuvádějte hesla, osobní údaje ani
   neanonymizované SQL nebo výpisy logů.
