# „Strazdas“ sąsajos auditas · macOS

## Svarbiausia išvada

Vartotojui reikia dviejų aiškių atsakymų. Kur tęsti darbą? Kas liks iš mano pakeitimų? Pirmą klausimą apsunkina didelės nerastų failų kortelės. Antrą – skirtumas tarp laikino nuotraukos redagavimo, „Done“ ir dokumento išsaugojimo.

### Kaip tikrinta

Palygintas pateiktas ankstesnės versijos vaizdas su vietiniu kodu ir veikiančios programos „Home“ prieinamumo medžiu. Jame matomi „Home“, „Join shared file“, paieška, failų kūrimo ir atidarymo veiksmai. Per macOS prieinamumo sąsają nepavyko patvirtinti perėjimo į naują dokumentą. Redagavimo išvados remiasi Rust kodu ir egui testais. Visas kelias iki pakartotinio atidarymo per Finder, VoiceOver kalba ir realių naudotojų elgesys dar neišbandyti.

## Prioritetai

| Svarba | Kur ir ką pastebėjau | Sprendimas ir patikra |
| --- | --- | --- |
| Kritinė | „Edit“ turi atskirą istoriją. Po istorijos sutrumpinimo tuščias „Undo“ sąrašas galėjo reikšti jau pakeistą nuotrauką. | Pataisyta. Atlikti daugiau nei 30 potėpių, atšaukti kiek leidžiama, bandyti užverti langą. Turi likti galimybė tęsti. |
| Kritinė | „Cancel“ iškart panaikindavo potėpius. Dokumento uždarymas nematė laikinų pakeitimų. | Pakeitus vaizdą prašoma pasirinkti „Keep editing“ arba „Discard changes“. Uždarymo užklausa pristabdoma. Atmetus pakeitimus grįžtama į dizainą. |
| Aukšta | „Done“ sujungia matomus sluoksnius. Pakartotinai įėjus į „Edit“ atskiri sluoksniai nebegrįžta. | Pataisyta. „Keep editable layers“ saugo sluoksnius ir kaukes .figcraft projekte. Patikrinta su dviem to paties vaizdo kopijomis ir paslėptu sluoksniu. Dalijantis tik matomu rezultatu rinktis PNG, nes ankstesni projekto duomenys gali išlikti. |
| Aukšta | Žemame lange netilpo parinktys. Siaurame lange „Done“ slinko kartu su įrankiais. | Parinktys slenka vertikaliai, patvirtinimo veiksmai atskirti nuo slenkančių įrankių. Papildomai tikrinti 1024 × 640, 1440 × 900 ir 125 % mastelį. |
| Aukšta | Ankstesnėje ekrano kopijoje trys nerasti failai užima visą pirmąją eilę. Nėra matomo kito žingsnio. | Kai nerasti visi rodomi failai, vietoje tuščių kortelių rodomas sąrašas ir patarimas prijungti diską arba atverti perkeltą failą. Įrašai ir vaizdo nuostata išsaugomi. Mišriam sąrašui dar praverstų „Locate…“. |
| Vidutinė | Pradiniame ekrane kairėje prasidėdavo skirtingo pločio blokai. Instrukcijos nustūmė failus žemyn. | Ankstesniame etape suderintas turinio plotis, sustiprintas šriftas ir failams suteiktas pirmumas. „Home“ žymi visą puslapį, „Recent files“ tik jo dalį. |
| Vidutinė | „Join with a code“ nepasakė, prie ko jungiamasi. | „Join shared file“ veda į bendro darbo sesiją su kvietimu. Patikrinta valdiklio užuomina. Dviejų kompiuterių ryšys netikrintas. |
| Vidutinė | Norint atpažinti panašius failus, tekdavo juos atidaryti. | „Home“ pažymėjus naujausią failą tarpas rodo didesnę miniatiūrą. Uždarius fokusas turi grįžti į tą pačią kortelę. Tai programos peržiūra. Finder plėtinys dar neįdiegtas. |
| Vidutinė | Piktogramos pasiekiamos per atskirą „Icons“ skiltį, kiti ištekliai išsklaidyti. | „Resources“ (⇧I) turi bendrą paiešką komponentams, piktogramoms, dokumento paveikslėliams ir vietiniams šriftams. |
| Vidutinė | Lango antraštėje „FigCraft“, macOS programos pavadinimas „Strazdas“. | Pradinio macOS lango pavadinimas pakeistas į „Strazdas“. Papildomų langų ir dialogų vardai dar tikrintini. |

## Kitas patikros etapas

1. Tuščiame profilyje vien klaviatūra sukurti dokumentą, importuoti nuotrauką ir rasti „Edit“. Patikrinti, ar visada matomas fokusas ir ar kiekvienas sluoksnio matomumo mygtukas įvardija sluoksnį.
2. Prieš „Done“ parodyti aiškų sluoksnių likimą ir dokumento išsaugojimo būseną. Imti 24 MP nuotrauką, palyginti skaidrumą po eksporto. Pertraukti darbą prieš ir po „Done“, patikrinti atkūrimą.
3. Optimizuotoje versijoje atskirai matuoti pirmo lango laiką, slinkimo ir piešimo 95-ojo procentilio kadro trukmę, didžiausią atminties naudojimą. 120 Hz ekranui vienas kadras trunka apie 8,3 ms. Pakartoti su 10 000 sluoksnių. Šie dydžiai yra bandymo tikslai.
4. Tikrinti šviesią ir tamsią išvaizdą, violetinį ir grafito akcentus, padidintą kontrastą ir sumažintą judesį. Teksto kontrasto tikslas 4,5:1, valdiklių 3:1. Vien spalva neturi reikšti pasirinkimo.

Kodo vietos – [pradžia](../crates/ui-egui/src/home.rs), [failai](../crates/ui-egui/src/home/home_recents.rs), [nuotraukos](../crates/ui-egui/src/photo.rs), [uždarymas](../crates/ui-egui/src/windows.rs), [bibliotekos](../crates/engine/src/icons.rs).
