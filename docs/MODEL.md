# Model uprawy i diagnoza

Opis tego, co liczy zakładka „Diagnoza uprawy" i polecenie `capsicum-fspm diagnose`:
równania, skąd są liczby, które z nich są założeniami i czego model nie potrafi.
Kod: `src/crop.rs` (bilans dzienny), `src/diagnosis.rs` (diagnoza),
`src/crop_graph.rs` (roślina 3D i auksyna).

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
podłoże się zalewa, a korzeniom brakuje tlenu.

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
- **Objawy** trafiają na właściwe liście. N, P, K i Mg są wycofywane ze starych liści,
  więc niedobór widać na dole. Ca i Fe nie są ruchliwe, więc brak widać w liściach,
  które wtedy rosły.
- **Porównanie**: każdy objaw jest „zgodny", „niewytłumaczony" (jest na roślinie, a nie
  wynika z podanych warunków, więc szukaj błędu w danych, choroby lub szkodnika) albo
  „niezgłoszony" (model go przewiduje, a Ty go nie widzisz).
- **Co by było, gdyby**: ta sama symulacja z jedną zmienioną rzeczą.

## Roślina 3D i auksyna

Liczba liści i owoców, ich wielkość oraz stan wynikają z modelu uprawy. Układ
przestrzenny jest schematyczny: 9 węzłów na pędzie głównym, potem rozwidlenie w każdym
węźle, jak u papryki. Rysowane są najwyżej 72 liście i 36 owoców. Na tym grafie działa
model kanalizacji auksyny. Wynik auksyny **nie wpływa** na diagnozę.

### Wygląd uszkodzeń

Liść jest **jednym węzłem** grafu: ma jeden bilans składników i jedno nasilenie każdego
objawu (może mieć kilka naraz). Rozkład uszkodzeń wewnątrz blaszki nie wynika z transportu
w liściu, tylko z reguł w `static/leaf.js`, liczonych dla każdego punktu blaszki z jego
odległości od nerwów, brzegu i czubka:

| Przyczyna | Wzór na liściu lub owocu |
|---|---|
| N | równomierne żółknięcie razem z nerwami, stare liście |
| P | ciemny, matowy liść, fiolet od nerwów i brzegów |
| K | żółty brzeg, który zasycha od czubka do środka, potem plamy między nerwami |
| Mg | żółto między nerwami, szerokie zielone pasy przy nerwach i u nasady |
| Fe | cienka zielona siatka na żółtym, potem białym tle, młode liście |
| Ca | młody liść zniekształcony, z postrzępionym martwym brzegiem |
| zasolenie | sucha końcówka i brzeg z ostrą granicą, bez żółtego pasa |
| Ca w owocu | plama od czubka: jasnobrązowa obwódka, ciemniejszy środek |

Opisy N, P, K, Mg i Fe, zasolenia oraz zgnilizny są w źródłach poniżej. Wygląd młodych liści
przy braku Ca oraz szerokość pasów i tempo ich rozrastania to przybliżenie. Źródła różnią się
co do K (jedno badanie widziało pierwsze objawy na młodych liściach) i koloru zgnilizny (od
jasnobrązowego po czarny).

## Założenia bez dobrego źródła

Te wartości dobrano tak, aby przebieg był rozsądny. Poprawiaj je w pierwszej kolejności,
jeśli symulacja rozmija się z Twoją rośliną:

- `kd`, pojemność buforowa i typowa zasobność podłoży (`MediumKind::props`),
- próg 0,9 mg/g wapnia w owocu oraz współczynniki dopływu wapnia. W literaturze nie ma
  ostrego progu,
- podatność na suchą zgniliznę i odporność na upał poszczególnych gatunków
  (np. +2 °C dla *C. chinense*),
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
