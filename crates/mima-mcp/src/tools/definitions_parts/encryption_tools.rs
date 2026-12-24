fn definitions_encryption_tools() -> Vec<Value> {
    match json!([
        {
            "name": "get_encryption_info",
            "title": "Inspect game encryption",
            "description": "Report whether a project or game folder uses encryption/obfuscation, \
                            its type, and whether Mima can decrypt it on read and re-encrypt it \
                            on Apply. For KiriKiri lists each root-level XP3 archive with protected \
                            entry/script counts and cipher modes; for RPG Maker reports encrypted \
                            image/audio asset settings. Takes `project` or an explicit `path`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "path": {
                        "type": "string",
                        "description": "Absolute game folder path (alternative to `project`; \
                                        works even before the game is registered)."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "verify_encryption_roundtrip",
            "title": "Verify protected archive round-trip",
            "description": "Read-only verification for KiriKiri Protected XP3 archives: decrypt \
                            every protected entry, re-encode/re-encrypt it in memory, and confirm \
                            the outer payload, ciphertext, Adler-32 and zlib stream match the \
                            original. Optionally restrict to one archive filename. Nothing is \
                            written to disk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "path": {
                        "type": "string",
                        "description": "Absolute game folder path (alternative to `project`)."
                    },
                    "archive": {
                        "type": "string",
                        "description": "Optional root-level archive filename, e.g. `data.xp3`."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }
    ]) {
        Value::Array(items) => items,
        _ => Vec::new(),
    }
}
