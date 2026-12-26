# Model uprawy i diagnoza

Opis tego, co liczy zakładka „Diagnoza uprawy" i polecenie `capsicum-fspm diagnose`:
równania, skąd są liczby, które z nich są założeniami i czego model nie potrafi.
Kod: `src/crop.rs` (bilans dzienny), `src/diagnosis.rs` (diagnoza),
`src/roots.rs` (korzenie i podłoże), `src/crop_graph.rs` (roślina 3D i auksyna).

## Co to jest, a co nie

Model liczy dzień po dniu bilans jednej rośliny w rzeczywistych jednostkach: światło,
woda, N, P, K, Ca, Mg, Fe, pH i zasolenie podłoża, wzrost i owoce. Diagnoza wynika z
tego przebiegu, a nie z listy reguł „objaw → przyczyna".

**Model nie był kalibrowany na danych z konkretnej uprawy.** Zakresy i kierunki zmian
sprawdzono z literaturą (testy w `tests/cultivation.rs`), ale plon w gramach traktuj
jako miarę porównawczą: „dwa razy więcej niż teraz" jest wiarygodniejsze niż „387 g".

## Kolejność obliczeń każdego dnia

### 1. Światło
Wszystkie sposoby podania światła są przeliczane na DLI (mol PAR/m²/dzień).

| Dane | Przeliczenie |
|---|---|
| lampa | PPFD · h · 0,0036 |
| luksy | słońce 54 lx, białe LED 67 lx na 1 µmol/m²/s |
| godziny słońca | promieniowanie poza atmosferą (FAO-56) · (0,25 · niebo + 0,5 · słońce/długość dnia) · 2,06 mol/MJ |

Ułamki dla balkonu, szklarni i parapetu to założenia. Pomiar jest zawsze lepszy.

### 2. Podlewanie i nawożenie
Skład z etykiety jest przeliczany z tlenków: P = 0,436·P₂O₅, K = 0,830·K₂O,
Ca = 0,715·CaO, Mg = 0,603·MgO. Nawozy wolno działające uwalniają się wykładniczo (95%
w podanym czasie). Nadmiar wody odpływa i zabiera rozpuszczone sole. Bez odpływu
podłoże się zalewa. Rozkład wody, soli i tlenu w głąb opisuje część
[Korzenie i podłoże](#korzenie-i-podłoże).

Amon, P, K, Ca i Mg są w równowadze między roztworem a cząstkami podłoża (stały
współczynnik podziału `kd`). Azotan i mocznik są w całości w roztworze.

### 3. pH podłoża
- **Zasadowość wody**, a nie samo jej pH, podnosi pH podłoża. Udział HCO₃⁻, który
  działa zasadowo, to 1/(1+10^(6,35−pH)). Woda zakwaszona do pH 5,8 traci ok. 78%
  zasadowości.
- Nitryfikacja: 2 mol H⁺ na mol NH₄-N. Hydroliza mocznika zużywa 1 mol H⁺ na mol N.
- Pobieranie NH₄⁺ uwalnia H⁺, pobieranie NO₃⁻ uwalnia część OH⁻.
- Zmiana pH = bilans / (pojemność buforowa · objętość). Dlatego w małej doniczce twarda
  woda szkodzi szybciej.

### 4. Dostępność składników
Pobieranie nasyca się ze stężeniem w roztworze (Michaelis-Menten). Do tego:
- **P** słabnie poniżej pH 5,5, powyżej 6,9 i w chłodzie.
- **Fe** strąca się przy wysokim pH. Połowa ginie z roztworu przy pH 6,0 (sole), 6,8
  (EDTA), 7,5 (DTPA), 9,5 (EDDHA).
- **Mg** i **Ca** konkurują z K⁺ i NH₄⁺.
- **Ca** płynie tylko z wodą: stężenie w soku ksylemu · transpiracja. Susza, zasolenie i
  bardzo suche powietrze ograniczają dopływ do owoców nawet przy dużej ilości wapnia w
  podłożu.

### 5. Wzrost
Przyrost = światło przechwycone · sprawność · temperatura · woda · zasolenie · korzenie ·
**najbardziej brakujący składnik** (prawo minimum Liebiga). Sprawność to ok. 1,6 g/MJ PAR
w pełnym letnim świetle. Zasolenie działa według Maasa-Hoffmana dla papryki: próg
ECe 1,5 dS/m, spadek 14% na każdy kolejny dS/m.

### 6. Owoce
Zawiązywanie zależy od temperatury nocy (najlepiej 15,5–21,5 °C), temperatury dnia (do
ok. 30 °C) i światła. Nadmiar azotu przesuwa wzrost w liście.

Ryzyko suchej zgnilizny wierzchołkowej rośnie, gdy nowe owoce dostają mniej niż 0,9 mg
Ca na g suchej masy.

## Diagnoza

- **Problemy** wynikają z przebiegu symulacji, a przy każdym podana jest liczba, z
  której wynika.
- **Objawy na liściach** pochodzą z modelu liścia (niżej). Pokazywane są wszystkie, które
  przekraczają próg widoczności, a nie tylko najsilniejszy. Nasilenie to średnia z czterech
  najbardziej uszkodzonych liści. Objawy na korzeniach pochodzą z modelu korzeni i porównanie
  wypomina ich brak tylko wtedy, gdy zaznaczysz choć jeden z nich. Pozostałe objawy (np. opadanie kwiatów) wynikają z problemów.
- **Porównanie**: każdy objaw jest „zgodny", „niewytłumaczony" (jest na roślinie, a nie
  wynika z podanych warunków, więc szukaj błędu w danych, choroby lub szkodnika) albo
  „niezgłoszony" (model go przewiduje, a Ty go nie widzisz).
- **Co by było, gdyby**: ta sama symulacja z jedną zmienioną rzeczą.

## Korzenie i podłoże

Kod: `src/roots.rs`. Podłoże ma 10 warstw, a korzenie to rosnąca w 3D sieć do 900 odcinków.
Każdy odcinek zastępuje też drobne korzonki, których osobno nie widać. Miejsce uszkodzeń nie
jest nigdzie zapisane: wynika z warunków w warstwie, przez którą korzeń przechodzi.

Każdego dnia:

1. **Woda** wchodzi od góry i wypełnia kolejne warstwy. Ile warstwa zatrzyma, mówi krzywa
   van Genuchtena i jej wysokość nad dnem. Przy dnie doniczki woda zostaje zawsze, więc niska
   doniczka jest wilgotniejsza od wysokiej. W gruncie podglebie ściąga wodę w dół.
2. **Sól** płynie z wodą, a zostaje tam, gdzie korzenie wodę zabrały. Suma soli jest zawsze
   równa tej z bilansu składników.
3. **Tlen** dyfunduje od powierzchni przez pory z powietrzem (Millington-Quirk), a zużywają go
   korzenie i mikroorganizmy. Zalane pory prawie go nie przepuszczają.
4. **Końcówki** rosną tam, gdzie jest woda, tlen, miejsce i ciepło. Przy ścianie skręcają i biegną
   wzdłuż niej.
5. **Obumieranie** zależy od warunków w warstwie. Najpierw giną cienkie korzonki. Odcinek poniżej
   martwego korzenia jest odcięty od rośliny.

| Przyczyna | Kiedy korzeń obumiera | Najwięcej na dobę |
|---|---|---|
| brak tlenu | poniżej 2 kPa (w powietrzu 21) | 30% |
| przesuszenie | poniżej 8% dostępnej wody | 8% |
| sól | powyżej EC 9 mS/cm w roztworze przy korzeniu | 12% |
| kwas | niskie pH i za mało Ca, który chroni końcówki | 15% |

**Wpływ na roślinę:**

- wodę i składniki pobierają tylko żywe korzenie z tlenem. Potrzeba ich ok. 7 g na m² liści,
- roślina widzi wodę i sól tam, gdzie ma korzenie, a nie średnią z doniczki,
- **Ca i Fe wchodzą głównie młodymi korzeniami** (do ok. 10 dni). Dlatego zgniłe lub ściśnięte
  korzenie dają suchą zgniliznę owoców i żółte młode liście, choć składników w podłożu nie brakuje,
- przy niedostatku wody lub korzeni więcej przyrostu idzie w korzenie, kosztem liści.

| Warunki (75 dni, reszta jak w przykładzie) | Co wychodzi z modelu |
|---|---|
| torf, 10 l | korzenie zdrowe, wypełniają doniczkę |
| doniczka 3 l | zbita bryła, 42% korzeni przy ścianie, plon ok. 40% |
| glina w doniczce | żywe tylko u góry, 59% zgniłych, plon ok. 20% |
| zalewanie bez odpływu | wszystkie zgniłe, roślina więdnie w mokrym podłożu |
| 0,3 l codziennie | sucha dolna część, drobne korzonki zaschnięte |
| pięciokrotna dawka 20-20-20 | spalone tam, gdzie zebrała się sól |

**Skąd są liczby.** Z literatury: krzywe retencji gleb mineralnych (Carsel i Parrish), ochrona
przez Ca przy niskim pH (Koyama 2001, rzodkiewnik), udział młodych korzeni w pobieraniu Ca
(cebula), co najmniej 10% powietrza w podłożu doniczkowym, śmierć końcówek bez tlenu w 8–24 h.
**Dobrane, bez danych dla papryki:** progi i tempo obumierania z tabeli, oddychanie korzeni,
tempo wydłużania i rozgałęziania, 7 g/m², 10 dni młodości, największe zagęszczenie 4 g/l.

**Czego tu nie ma:** patogenów (w mokrym podłożu *Pythium* i *Phytophthora* zwykle przyspieszają
gnicie), nagrzewania ścian doniczki na słońcu, bryły odpychającej wodę po wyschnięciu, różnic
pH i składników między warstwami (warstwy różnią się wodą, solą i tlenem) oraz kształtu innego
niż walec o wysokości równej średnicy.

## Roślina 3D i auksyna

Liczba liści i owoców, ich wielkość oraz stan wynikają z modelu uprawy. Układ
przestrzenny jest schematyczny: 9 węzłów na pędzie głównym, potem rozwidlenie w każdym
węźle, jak u papryki. Korzenie pochodzą wprost z modelu korzeni. Rysowane są najwyżej 72 liście i 36 owoców. Na tym grafie działa
model kanalizacji auksyny. Wynik auksyny **nie wpływa** na diagnozę.

## Liść od środka

Kod: `src/canopy.rs` (liście na roślinie) i `src/blade.rs` (wnętrze blaszki). Żaden objaw nie
ma wpisanego miejsca na liściu ani numeru liścia. Miejsce wynika z ułożenia nerwów i z tego,
jak dany składnik się porusza. Wszystkie liście i wszystkie składniki liczone są zawsze, więc
kilka błędów naraz daje objawy nakładające się na tym samym liściu.

### Podział między liście

Liście pojawiają się po kolei, w miarę wzrostu powierzchni z modelu uprawy (najwyżej 72; w
większej koronie jeden zastępuje kilka w tym samym wieku). Każdego dnia:

- światło maleje w głąb korony (`exp(−0,6·LAI)`), a z nim transpiracja liścia,
- sok z korzeni dzieli się według transpiracji. Część N, P, K, Mg i Fe trafia od razu do
  miejsc wzrostu, wapń płynie tylko z wodą,
- rosnące liście i owoce ściągają łykiem N, P, K i Mg z liści dorosłych, tym więcej, im więcej
  jest tam do oddania. Ca i Fe nie wracają.

Dlatego brak N, P, K, Mg zaczyna się na dole, a brak Ca i Fe na górze. Suma N, P, K i Mg w
liściach zgadza się z zawartością w modelu uprawy (sprawdza to test).

### Blaszka

Blaszka to siatka 1110 węzłów (ok. 2 × 2 mm): nerw główny, 16 nerwów bocznych, nerw brzeżny i
miękisz. Kolejność obliczeń każdego dnia:

1. **Woda.** Dopływ do węzła = odpływ + parowanie. Z tego wynika potencjał wody i to, ile soku
   płynie każdym połączeniem. Na nerwy przypada 67% spadku potencjału (w literaturze 12–74%,
   średnio ok. połowy).
2. **Składniki z wodą.** Węzeł pobiera część tego, co obok niego przepływa, reszta płynie dalej.
   Jeśli tkanka bierze składnik szybciej niż wodę (Fe, Mg), sok ubożeje i pola między nerwami
   dostają mniej. Jeśli wolniej (sól), sok się zagęszcza i odkłada się na końcu drogi. Wapń
   dodatkowo wiąże się z ładunkami ścian naczyń, jak na wymieniaczu jonowym, więc sok traci go
   wzdłuż nerwów i najmniej dociera do czubka i brzegu.
3. **Łyko i wzrost.** Eksport proporcjonalny do lokalnej zawartości ponad minimum, wzrost
   rozcieńcza zawartość.
4. **Dyfuzja** między komórkami: szybka dla K, wolniejsza dla N i P, słaba dla Mg, śladowa dla
   Fe, żadna dla Ca.
5. **Turgor** = potencjał wody + ciśnienie osmotyczne komórki. Potas z anionami daje większość
   osmotyki, sól w ścianach komórkowych ją odbiera. Poniżej 0,2 MPa tkanka się starzeje,
   poniżej 0,05 MPa obumiera.
6. **Barwniki.** Synteza chlorofilu to iloczyn lokalnej dostępności N, Mg i Fe, więc niedobory
   się mnożą. Karoteny trzymają się dłużej (stąd żółty), a znikają przy braku Fe (stąd prawie
   biały). Brak P daje antocyjany. Kolor na ekranie to tylko przeliczenie tych czterech liczb.

### Co wychodzi samo, a co nie

| Przyczyna | Wynik modelu | Zgodność z opisami |
|---|---|---|
| N | równomierne blednięcie razem z nerwami, od dołu | dobra |
| Mg | żółty brzeg i pola między nerwami, zielone pasy przy nerwach, od dołu | dobra |
| Fe | ostra zielona siatka na żółtym, potem kremowym tle, młode liście | dobra |
| zasolenie | martwy czubek i brzeg, zielony środek, stare liście | dobra |
| K | żółknięcie, potem martwica od czubka i między nerwami w stronę brzegu | częściowa: w naturze mocniej trzyma się samego brzegu, a tu przy silnym niedoborze obejmuje też liście w środku korony |
| przesuszenie | czubek i pola między nerwami | dobra |
| P | równomiernie ciemny i fioletowy | częściowa: w naturze fiolet jest mocniejszy przy nerwach i od spodu |
| Ca | martwica od czubka i brzegu młodych liści, zielony środek | dobra; skręcanie liścia jest nadal z reguły |

Test `patterns_vanish_with_their_mechanism` sprawdza, że to skutek transportu: gdy żelazo może
swobodnie dyfundować, znika zielona siatka. Gdy sól jest pobierana jak woda, znika przypalony
brzeg, a gdy wapń nie wiąże się ze ścianami naczyń, brzeg młodego liścia dostaje go tyle co środek.

### Co jest zmierzone, a co dobrane

- **Z literatury:** gromadzenie się soli na końcach strumienia transpiracji, udział nerwów w
  oporze, przewodność liścia rzędu 10 mmol/m²/s/MPa, grubość warstwy granicznej, wycofywanie
  N, P, K, Mg i brak wycofywania Ca, Fe, wiązanie Ca w ścianach naczyń. Próg martwicy z braku Ca
  (początek przy 1,3 mg/g, śmierć przy 0,3) oparto na sałacie: martwica zaczynała się przy ok.
  0,4 mg/g, a czubek miał 0,3, gdy cała tkanka miała 0,7.
- **Dobrane:** pobieranie względem wody i preferencja pochwy nerwu (`TRAITS`), współczynniki
  dyfuzji (rząd wielkości ze swobodnej dyfuzji × opór plazmodesm), udział składników idących
  prosto do miejsc wzrostu (`DIRECT`), progi turgoru i tempo obumierania. Dla papryki nie
  znalazłem pomiarów. Dobrano je tak, by zdrowy liść był zielony, a pojedyncze niedobory
  przypominały opisy. Miejsce objawu wynika więc z mechanizmu, ale siła i ostrość wzoru z tych liczb.
- **Hipoteza:** że brzeg przy braku K i przy zasoleniu zamiera z utraty turgoru. Dla soli
  (hipoteza Oertliego) dane są sprzeczne: ryż ją potwierdza, kukurydza i bawełna nie. Dla K nie
  znalazłem źródła, które wyjaśnia mechanizm.
- **Nadal z reguł:** wygląd suchej zgnilizny na owocu, zwijanie i zniekształcenie blaszki w 3D.
- **Bez sprzężenia zwrotnego:** martwa tkanka liścia nie zmniejsza jeszcze fotosyntezy w modelu
  uprawy, a wzrost ogranicza tam nadal najsilniejszy niedobór (prawo Liebiga).

## Założenia bez dobrego źródła

Te wartości dobrano tak, aby przebieg był rozsądny. Poprawiaj je w pierwszej kolejności,
jeśli symulacja rozmija się z Twoją rośliną:

- `kd`, pojemność buforowa i typowa zasobność podłoży (`MediumKind::props`),
- próg 0,9 mg/g wapnia w owocu oraz współczynniki dopływu wapnia. W literaturze nie ma
  ostrego progu,
- podatność na suchą zgniliznę i odporność na upał poszczególnych gatunków
  (np. +2 °C dla *C. chinense*),
- progi i tempo obumierania korzeni, ich oddychanie i wzrost,
- wpływ nadmiaru azotu na owocowanie,
- przeliczniki światła dla balkonu, szklarni i parapetu.

## Czego model nie widzi

Chorób, szkodników, wirusów, zapylenia, cięcia, niedoboru B, Mn, Zn, Cu i S, toksyczności
chlorków oraz zmian pogody. Warunki są stałe przez cały okres: jeśli mocno się zmieniły,
policz okresy osobno.

## Źródła

- Zakresy składników w liściach papryki: [OMAFRA](https://cropipm.omafra.gov.on.ca/en-ca/soil-diagnostics/plant-tissue-analysis/pepper-nutrient-sufficiency-ranges)
- Sucha zgnilizna wierzchołkowa: [UF/IFAS SS497](https://edis.ifas.ufl.edu/publication/SS497/pdf), [Mayorga i in. 2020](https://nambeesanlab.uga.edu/files/2020/09/Mayorga-et-al.-2020.pdf), [UGA C938](https://openscholar.uga.edu/record/25057/files/C938.pdf)
- Wygląd niedoborów: [papryka słodka, UNESP](https://repositorio.unesp.br/items/21d95c3b-2d07-417c-90b0-b95a1b9b5e56/full), [Yara, potas](https://www.yara.co.uk/crop-nutrition/sweet-pepper/nutrient-deficiencies-pepper/potassium-deficiency-pepper/), [chili, celkau.in](https://celkau.in/crops/vegetables/chilli/deficiency.php), [zasolenie, UMD](https://extension.umd.edu/resource/high-soluble-salts-problem-some-high-tunnels), [zgnilizna, NC State](https://content.ces.ncsu.edu/blossom-end-rot-of-tomato-pepper-and-watermelon)
- Światło: [MSU](https://bluedynamo.msu.edu/uploads/resources/pdfs/lightingvegetables.pdf), [Purdue HO-238](https://www.extension.purdue.edu/extmedia/HO/HO-238-B-W.pdf)
- Zasadowość wody: [Purdue HO-242](https://www.extension.purdue.edu/extmedia/HO/HO-242-W.pdf), [UMass](https://www.umass.edu/agriculture-food-environment/book/export/html/9860)
- Zasolenie: [USDA](https://www.ars.usda.gov/ARSUserFiles/20360500/pdf_pubs/P2246.pdf), [FAO](https://www.fao.org/4/Y4263E/y4263e0e.htm)
- Temperatura i zawiązywanie: [Ontario](https://www.ontario.ca/page/extreme-temperature-effects-tomato-and-pepper-crops), [University of Maryland](https://extension.umd.edu/resource/poor-blossom-and-fruit-set-vegetables)
- Zakwaszanie przez nawozy: [Kansas State MF1065](https://bookstore.ksre.ksu.edu/pubs/MF1065.pdf)
- Chelaty żelaza: [HortScience 60(3)](https://journals.ashs.org/view/journals/hortsci/60/3/article-p404.xml)
- Sól i inne substancje na końcach strumienia wody w liściu: [Canny](https://pubmed.ncbi.nlm.nih.gov/33874453/), [J. Exp. Bot. 62:2233](https://academic.oup.com/jxb/article/62/7/2233/583334), [bor w bananie](https://pubmed.ncbi.nlm.nih.gov/22765264/)
- Wapń: [Barta i Tibbitts 2000](https://www.sciencegate.app/document/10.21273/jashs.125.3.294), [wymiana jonowa w naczyniach](https://pmc.ncbi.nlm.nih.gov/articles/PMC543171), [objawy u papryki, Yara](https://www.yara.co.uk/crop-nutrition/sweet-pepper/nutrient-deficiencies-pepper/calcium-deficiency-pepper/), [TNAU](https://agritech.tnau.ac.in/agriculture/plant_nutri/chillies_calcium.html)
- Opór wodny liścia: [PMC4528767](https://pmc.ncbi.nlm.nih.gov/articles/PMC4528767), [PMC5291720](https://pmc.ncbi.nlm.nih.gov/articles/PMC5291720), [Scoffoni i Sack 2017](https://sites.lifesci.ucla.edu/eeb-sacklab/wp-content/uploads/sites/71/2017/12/ScoffoniSack_2017_JXB.pdf)
- Hipoteza Oertliego: [ryż, za](https://core.ac.uk/works/4079964), [kukurydza i bawełna, przeciw](https://agris.fao.org/search/en/records/65e01db763b8185d9cb168c1)
- Żelazo w liściu: [PMC3895801](https://pmc.ncbi.nlm.nih.gov/articles/PMC3895801), [Frontiers 2014](https://www.frontiersin.org/articles/10.3389/fpls.2014.00002/full)
- Wycofywanie składników ze starych liści: [Maillard i in. 2015](https://pmc.ncbi.nlm.nih.gov/articles/PMC4429656), [UF/IFAS HS1373](https://edis.ifas.ufl.edu/publication/HS1373/pdf)
- Dyfuzja między komórkami: [Liesche i Schulz 2013](https://pmc.ncbi.nlm.nih.gov/articles/PMC3685819)
- Podłoże i powietrze przy korzeniach: [UC ANR](https://ucanr.edu/node/101549), [University of Arkansas](https://greenhouse.hosted.uark.edu/Unit07/Printer_Friendly.html), [krzywe retencji podłoży](https://woodsubstrates.cals.ncsu.edu/wp-content/uploads/sites/39/2020/02/hydrological-properties-moisture-retention.pdf)
- Korzenie bez tlenu: [PMC159329](https://pmc.ncbi.nlm.nih.gov/articles/PMC159329), [PMC1066370](https://pmc.ncbi.nlm.nih.gov/articles/PMC1066370), [PMC1064246](https://pmc.ncbi.nlm.nih.gov/articles/PMC1064246)
- Pobieranie Ca przez młode i stare korzenie: [cebula, PMC419852](https://pmc.ncbi.nlm.nih.gov/articles/PMC419852). Ca przy niskim pH: [Koyama i in. 2001](https://pubmed.ncbi.nlm.nih.gov/11283181)
- Wielkość doniczki: [papryka](https://agris.fao.org/search/en/records/65df1c4e4c5aef494fdfd104), [Poorter i in., metaanaliza](https://www.esalq.usp.br/lepse/imgs/conteudo_thumb/Pot-size-matters-a-meta-analysis-of-the-effects-of-rooting.pdf)
- Choroby korzeni, których model nie liczy: [UC IPM](https://ipm.ucanr.edu/agriculture/peppers/root-and-crown-rots-and-damping-off-diseases/)
