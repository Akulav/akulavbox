# Third-party browser builds

Served as they are at `/hub/vendor/…` (`server/src/assets.rs`). Not written here, and not checked by lint.

- `vue.js`: Vue 3's ES module browser build, `dist/vue.esm-browser.prod.js` of the `vue` package
  (3.5.47, MIT licence). To update it, download that file of the new version from the npm registry
  (for example `npm pack vue@3` and take `package/dist/vue.esm-browser.prod.js` from the archive),
  save it here as `vue.js` and run `npm run check`.
