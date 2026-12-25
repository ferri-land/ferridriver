# Cucumber's HTML formatter

`main.js.gz`, `main.css` and `icon.url` are from the npm package
`@cucumber/html-formatter` 25.0.1 (`dist/main.js`, compressed with `gzip -9n`,
`dist/main.css` and `dist/src/icon.url`), under the licenses beside them. The
`cucumber-html` reporter writes them into its page.

To take a newer one:

```sh
npm pack @cucumber/html-formatter && tar xzf cucumber-html-formatter-*.tgz
gzip -9nc package/dist/main.js > main.js.gz
cp package/dist/main.css package/dist/src/icon.url package/LICENSE package/dist/main.js.LICENSE.txt .
```
