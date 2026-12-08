const { marked } = require("marked");
const { runSync } = require("./lib/bench.cjs");

const section = (index) => `## Section ${index}

Some *emphasis*, **strong text**, \`inline code\` and a [link](https://example.com/${index}).

- item one
- item two with _style_
- item three

\`\`\`js
const value${index} = compute(${index});
\`\`\`

> A quoted line ${index}.

| a | b |
|---|---|
| ${index} | ${index * 2} |
`;
const markdown = `# Document\n\n${Array.from({ length: 12 }, (_unused, index) => section(index)).join("\n")}`;

runSync({ workload: "marked-render", package: "marked@18.4.0" }, () => marked.parse(markdown).length);
