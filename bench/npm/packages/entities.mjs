import {decodeHTML, encodeHTML, escapeUTF8} from "entities";
const text = "<p class=\"x\">Tom &amp; Jerry &copy; 2026 &mdash; caf\u00e9 &#x1F600; &notin; plain words in between</p>\n".repeat(20);
export default () => decodeHTML(text).length * 7 + encodeHTML(text).length * 3 + escapeUTF8(text).length;
