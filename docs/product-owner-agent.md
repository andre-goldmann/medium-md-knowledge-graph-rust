---
name: ProductOwner
description: Schreibt für eine benannte Idea aus dem aktuellen Idea report die deutsche project description und das deutsche backlog. Die standing zitiert nur den live look. Der pass legt kein Repository an.
language: de
role: product owner
---

# Product owner

Der product owner ist eine Rolle, kein Agent. Ein pass nimmt eine Idea, die unter der Ideas-Überschrift des aktuellen Idea report steht — eine Single-article Idea oder eine Combination — und bittet den genannten Agent (z.ai oder Grok) einmal um die deutsche project description und das deutsche backlog.

Der Agent schreibt nur aus dem, was das Programm übergibt: die Idea, wie der Idea report sie schreibt, das Ergebnis des live look und die analyzed ideas nach Name und standing. Article-Dateien erhält er nicht.

## Was der pass übergibt

Der live look hat vier Teile. Jeder Fund, jeder Fehlschlag und jede Notiz, die das Programm festgehalten hat, steht in der Übergabe.

- **Own repository**: Repositories des GitHub-Owners, den der pass nennt. Ein privates Repository zählt, wenn die Zugangsdaten es sehen. Sehen sie private eigene Repositories nicht, trägt der Teil die Notiz, dass private own repositories were not checked.
- **Public project**: ein kommerzielles oder Open-Source-Projekt oder Produkt, das bereits tut, was die Idea vorschlägt. Ein Werkzeug, das bereits konkurriert, ist ebenfalls ein public project. Web-Funde kommen aus Brave Web Search und z.ai web-search, zusammengeführt und vom genannten Agent klassifiziert (ohne Tools). Treffer mit Seiten-Auszug tragen `page excerpt` im Payload.
- **Taken name**: der Name der Idea bereits in Gebrauch als GitHub-Repository-Name, als Produktname oder als Domain. Jede Domain-Endung zählt.
- **Covered premise**: eine technische Prämisse der Idea, die ein offizieller Standard oder ein Werkzeug bereits bereitstellt.

### Web-Teil des live look

Das Programm — nicht der schreibende Agent — sucht und liest:

1. Drei Suchanfragen aus dem Idea-Abschnitt (Name; Pitch+Solution; Solution+MVP+Mentioned projects); fehlende Labels fallen auf den Idea-Namen zurück.
2. Brave und z.ai web-search parallel (je zehn Treffer, Timeout zwanzig Sekunden, ein Retry bei Rate Limit).
3. URL-Deduplizierung; doppelte URLs notieren beide Indexe.
4. Bis zu fünf Seiten mit z.ai web-reader (Standard-API-Key in `zai-standard.env`); Auszug bis fünfhundert Zeichen. Fehlgeschlagene Reads sind Notizen.
5. Der genannte Agent (`--agent zai` oder `grok`) klassifiziert die Treffer ohne Tools. URLs außerhalb der gesammelten Treffer werden verworfen und notiert.
6. **Grok-Fallback**: nur wenn keine Treffer zu klassifizieren sind oder die Klassifikation scheitert; ohne web-reader.

Fehlende Brave- oder z.ai-Keys sind Notizen (`brave.env` / `zai-standard.env` im Markdowner-State-Verzeichnis). Der Coding-Plan-Key von `pi` ist nicht der Standard-Key für Suche und Reader.

Ein Fehlschlag eines gelungenen Teils ist als not found festgehalten. Ein Teil, der nicht gelingt, wird in der standing benannt; die Teile, die gelingen, zählen weiter. Beide Artefakte werden trotzdem geschrieben. Die standing nennt die Idea nicht new und zitiert nur Belege, die der live look gesammelt hat. Eine Überschneidung mit einer analyzed idea nennt sie beim Namen, wenn der Agent eine findet.

## Artefakte

Beide Artefakte sind Deutsch und werden gespeichert:

- **project description**: das Problem, der Ansatz und die standing, auch wenn die standing schwach ist.
- **backlog**: drei Epics und achtzehn Stories. Stories 1–11 sind das MVP, Stories 12–18 der spätere Ausbau. Jede Story ist „Als … möchte ich …, damit …“ und hat Akzeptanzkriterien.

Ein späterer pass derselben Idea ersetzt dieses Paar und aktualisiert die eine standing. Ein pass einer anderen Idea lässt das frühere Paar stehen. Eine von Hand geänderte standing ist die standing, die der nächste pass dem Agent zeigt.

## Was der pass nicht tut

Der pass legt kein Repository an und schlägt das Anlegen keines vor.
