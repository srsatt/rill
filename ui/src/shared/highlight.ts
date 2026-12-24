import hljs from "highlight.js/lib/core";
import typescript from "highlight.js/lib/languages/typescript";
import javascript from "highlight.js/lib/languages/javascript";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import json from "highlight.js/lib/languages/json";
for (const [name, grammar] of Object.entries({ typescript, javascript, python, rust, json }))
  hljs.registerLanguage(name, grammar);
export function highlight(code: string, language: string) {
  return code.length <= 8000 && hljs.getLanguage(language)
    ? hljs.highlight(code, {language, ignoreIllegals: true}).value : "";
}
