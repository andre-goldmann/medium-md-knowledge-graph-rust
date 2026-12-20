# Medium reading

An offline reading of Medium articles saved as Markdown: a graph of articles and the concepts they share, and product ideas grounded in that graph. Markdowner admits new Articles from Medium mail in each mail account into the Article library on the admitting machine, and opens every Article link with the opening account. The canonical library is the copy this reading opens in place. The graph holds every Article in that canonical library. The product owner's standing may also use a live look.

## Language

### The library

**Markdowner**:
The role that admits a new Article into the Article library from Medium mail in each mail account. It opens every Article link with the opening account.
_Avoid_: session

**Mail account**:
A Gmail inbox Markdowner reads Medium mail from. Each mail account belongs to its own Medium account. Markdowner reads two.
_Avoid_: Gmail account, Google account, first account, second account

**Opening account**:
The Google identity of the one Medium session that opens every Article link. It is the first Google identity, and that Medium session holds the membership.
_Avoid_: Gmail account, first account, Medium account

**Article library**:
The Articles Markdowner has admitted. Markdowner writes each new Article on the admitting machine. The canonical library is the copy this reading opens in place. This reading does not change an Article. The graph and the Idea artifacts live with the canonical library.
_Avoid_: corpus, vault, articles folder

**Library home**:
The directory named as the canonical library. Articles sit at that root. Generated graph and Idea outputs live in named subfolders of that home.
_Avoid_: articles folder, data directory

**Root Article scan**:
The rule that only Markdown Articles directly under the library home, or under `articles/` when no library home is set, are Articles. A nested Markdown Article is not read.
_Avoid_: recursive scan, walk

**Medium post id**:
The 12 hex characters that identify an Article. Markdowner admits an Article only when the Article library has none with that id.
_Avoid_: slug, filename, URL

**Preview**:
A Medium page whose body a membership wall cuts short. Markdowner does not admit it.
_Avoid_: excerpt, teaser, truncated article

**Arrival email**:
Mail from `noreply@medium.com` in a mail account that an Article arrived in. It has a subject and may have a calendar day. A relative publication date on that Article stays as printed and is counted back from that day only when the day is present.
_Avoid_: Quelle, source, paste

**Link list**:
A named list of Article URLs. An Article already admitted from one has no arrival email. A publication day the page shows, including "N days ago" counted back once from the day of that pass, is stored as an absolute day. Markdowner no longer admits from a link list.
_Avoid_: digest

### The graph

**Article**:
A Medium post saved as Markdown. It has a title, and it may have an author, a publication date, and a canonical URL. The file is never modified.
_Avoid_: file, document, page, post

**Publication date**:
The calendar day an Article was published. A relative day still written on the Article is counted back from the arrival email's day when that day is present, and that day stays fixed. A link-list Article stores an absolute day instead. Some Articles have none.
_Avoid_: Veröffentlicht, timestamp

**Concept**:
A canonical name from the controlled vocabulary for something Articles mention, such as a technology or a design approach, together with its aliases.
_Avoid_: topic, keyword, tag

**Generic concept**:
A Concept that appears in more than half of the Articles.
_Avoid_: stop concept, broad concept, stop-word

**Candidate**:
A noun phrase discovered in Article text that is not in the Concept vocabulary.
_Avoid_: topic

**Related-article report**:
The ranked, evidence-cited account of which other Articles connect to one Article, and why.
_Avoid_: report

**Obsidian vault**:
The exported vault of Article notes, Concept pages, and graph data that Obsidian opens.
_Avoid_: exported folder

### Ideas

**Agent**:
The hosted service asked to propose Ideas for one run. It is either z.ai or Grok.
_Avoid_: model, endpoint, provider, Ollama, LM Studio

**Idea**:
A proposed new project, SaaS, feature, or MCP server, grounded in one or more Articles that were read. The proposal is its solution, monetization, target group, MVP scope, effort, and a rating from 1 to 5. A run ranks Ideas by that rating and keeps the highest-rated Ideas up to its limit. The Articles, Mentioned projects, and evidence it cites come from the graph.
_Avoid_: topic

**Mentioned project**:
A project, repository, tool, framework, or MCP server named in an Article. It may be part of an Idea, and a repository link on it is a URL written in that Article.
_Avoid_: building block

**Article brief**:
The stored reading of one Article: a paraphrase, the problem, the approach, and its Mentioned projects. The Agent writes it from the Article, and a later run uses it in place of the file.
_Avoid_: summary, excerpt

**Idea history**:
The set of Idea names and short pitches already proposed. Both Agents share the one set.
_Avoid_: previous ideas

**Single-article Idea**:
An Idea grounded in exactly one Article.
_Avoid_: single idea, solo idea

**Combination**:
An Idea grounded in two or more Articles. Every pair of those Articles has evidence: a Concept that appears in at most half the Articles in the run, an explicit link from one Article to another, or semantic similarity at the graph’s threshold. A Generic concept does not count as that shared Concept, and neither does a Concept that selected the Articles for the run.
_Avoid_: folder pairing, topic cluster, chain

**Platform fit**:
The optional mark on an Idea that would help a part the existing sales platform already has — about 25 Spring Boot services and 2 Angular frontends — named in one sentence. It is absent when the Idea would only add another service on that stack, and the report shows the absence as none.
_Avoid_: stack match, framework coincidence

**Idea report**:
The human-readable account of the Ideas proposed in one run. It names the Agent that was asked, once.
_Avoid_: report

**Product owner**:
The role that takes one Idea named under the current Idea report's Ideas heading — a Single-article Idea or a Combination — gathers the live look and the own repositories, and asks an Agent for that Idea's project description and backlog.
_Avoid_: prototyper

**Project description**:
The German account of one Idea as a project: the problem, the approach, and its standing, including when that standing is weak.
_Avoid_: README, specification

**Standing**:
The product owner's judgement of how one Idea compares with the graph, the live look, and analyzed ideas, citing only evidence the program gathered. A part of the live look that did not succeed is named and the parts that succeeded still count; the standing does not call the Idea new.
_Avoid_: rating, score, verdict

**Live look**:
The evidence the program gathers for one pass: own repositories, public projects, taken names, and covered premises. Each pass searches Brave, or a fallback index in Brave's place, paired with z.ai. The web part may read pages for excerpts, classifies hits with the named Agent, and falls back to Grok web search only when classification cannot run on gathered hits.
_Avoid_: rating

**Fallback index**:
Exa, then Tavily, then Firecrawl, used in Brave's place in the live look after the previous index has exhausted its quota or credits, or a fallback index has a missing or unusable API key. Each pass tries Brave first. Hits already gathered stay; the failed query and later queries in that pass use the next index. Each returns titles, URLs, and snippets. A burst rate limit retries the same index. A missing or unusable Brave key, a timeout, and empty results stay notes.
_Avoid_: backup search engine, secondary search, search engine chain

**Own repository**:
A repository under the GitHub owner named for the pass. That owner is andre-goldmann unless the pass names another. A private repository counts when the credential can see it. When it cannot, the standing says private own repositories were not checked.
_Avoid_: repository

**Public project**:
A commercial or open-source project or product the live look finds that already does what the Idea proposes.
_Avoid_: competing product

**Taken name**:
The Idea's name already in use as a GitHub repository name, a product name, or a domain the live look finds to be that name. Any domain ending counts. A miss is recorded as not found.
_Avoid_: name collision

**Covered premise**:
A technical premise of the Idea that the live look finds already provided by an official standard or by a tool. A miss is recorded as not found.
_Avoid_: existing tool

**Analyzed idea**:
An Idea that already has a project description and a backlog, remembered by its name and its one current standing, which a person may edit and the next pass trusts. A later pass on the same Idea replaces the pair and updates the standing; a later pass on a different Idea cites an overlap and still writes its own pair.
_Avoid_: written-up idea

**Backlog**:
The German work for the project in one project description: three epics and eighteen stories. Stories 1–11 are the MVP. Stories 12–18 are the later expansion. Each story is „Als … möchte ich …, damit …“ and has acceptance criteria.
_Avoid_: issue list, ticket list
