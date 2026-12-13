// Same actual Rust/SQLite adapter and browser environment as literal search.
process.env.VSS_SEARCH_SEMANTIC='1'
await import('./search-sqlite.mjs')
