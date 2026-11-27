# ag-quality-lineage-pages todo

- [x] Quality tab on a table: latest result of every check naming it (pass, fail, warn, value, when, pipeline and step as links), a small trend, an empty state explaining checks are pipeline steps.
- [x] Lineage tab (tables, views, volumes, models, feature views, endpoints): left-to-right graph with a small dependency-free SVG layout, depth 1 to 3, node click opens the object, edge click shows the run or pipeline (name, when, who), hidden nodes simply absent, empty state.
- [x] Mock layer until `cx-quality-check-step` and `cx-lineage` are integrated.
- [x] E2E step in workflow.spec.mjs opening table's Lineage tab and handoff notes.
