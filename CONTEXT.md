# Medium reading

An offline reading of Medium articles saved as Markdown: a graph of articles and the concepts they share, and product ideas grounded in that graph.

## Language

### The graph

**Article**:
A Medium post saved as Markdown. It has a title, and it may have an author, a publication date, and a canonical URL. The file is never modified.
_Avoid_: file, document, page, post

**Publication date**:
The calendar day an Article was published. A relative day in the file is counted back from the day of the email the Article arrived in, and that day stays fixed. Some Articles have none.
_Avoid_: Veröffentlicht, timestamp

**Concept**:
A canonical name from the controlled vocabulary for something Articles mention, such as a technology or a design approach, together with its aliases.
_Avoid_: topic, idea, keyword, tag, candidate

**Generic concept**:
A Concept that appears in more than half of the Articles.
_Avoid_: stop concept, broad concept, stop-word

**Candidate**:
A noun phrase discovered in Article text that is not in the Concept vocabulary.
_Avoid_: concept, topic

**Related-article report**:
The ranked, evidence-cited account of which other Articles connect to one Article, and why.
_Avoid_: idea report, report

### Ideas

**Agent**:
The hosted service asked to propose Ideas for one run. It is either z.ai or Grok.
_Avoid_: model, endpoint, provider, Ollama, LM Studio

**Idea**:
A proposed new project, SaaS, feature, or MCP server, grounded in one or more Articles that were read. The proposal is its solution, monetization, target group, MVP scope, and effort. The Articles, Mentioned projects, and evidence it cites come from the graph.
_Avoid_: concept, topic, article, mentioned project

**Mentioned project**:
A project, repository, tool, framework, or MCP server named in an Article. It may be a building block of an Idea, and a repository link on it is a URL written in that Article.
_Avoid_: idea, concept

**Article brief**:
The stored reading of one Article: a paraphrase, the problem, the approach, and its Mentioned projects. The Agent writes it from the Article, and a later run uses it in place of the file.
_Avoid_: summary, excerpt, article

**Idea history**:
The set of Idea names and short pitches already proposed. Both Agents share the one set.
_Avoid_: idea report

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
_Avoid_: related-article report, report
