fn definitions_project_tools() -> Vec<Value> {
    match json!([
        {
            "name": "list_projects",
            "title": "List translation projects",
            "description": "List every project known to Mima with its id, name, engine, game path, \
                            and translation counts. Call this first, then pass a project's id (or \
                            a unique name/path substring) to the other tools. By default counts \
                            come from projects.json (fast); set refresh=true to recount every \
                            project from its extracted strings cache.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "refresh": {
                        "type": "boolean",
                        "default": false,
                        "description": "Recount strings and translations from each strings.jsonl cache."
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
            "name": "create_project",
            "title": "Create or update a translation project",
            "description": "Register a local RPG Maker MV/MZ, KiriKiri, Ren'Py or TyranoScript game folder as a Mima project. \
                            For RPG Maker the path may be the game root, its `www`/`Game` folder, \
                            or `www/Game`; KiriKiri games are registered from the folder containing \
                            the `.xp3` archives; Ren'Py games from the folder containing `game/`; \
                            TyranoScript games from the folder containing `resources/app.asar` or loose `data/scenario/*.ks`. \
                            By default this also extracts the game's strings \
                            into the project cache so the translate tools work immediately (large \
                            games can take a while). Calling it again for the same folder keeps \
                            its id and existing translations and can update settings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute path to the game folder."
                    },
                    "name": {
                        "type": "string",
                        "description": "Display name. Defaults to the game folder name."
                    },
                    "source_language": {
                        "type": "string",
                        "description": "Source language override. Omit to use the app default."
                    },
                    "target_language": {
                        "type": "string",
                        "description": "Target language override. Omit to use the app default."
                    },
                    "style": {
                        "type": "string",
                        "enum": ["default", "faithful", "natural", "localized"],
                        "default": "default",
                        "description": "Tone/style preset. `default` follows the app default."
                    },
                    "translate_plugins": {
                        "type": "boolean",
                        "default": false,
                        "description": "Also extract hardcoded strings from js/plugins/*.js."
                    },
                    "force_tyrano_replace": {
                        "type": "boolean",
                        "default": false,
                        "description": "TyranoScript only: directly replace scenario strings instead of using the built-in data/others/lang/mima.json language pack."
                    },
                    "extract": {
                        "type": "boolean",
                        "default": true,
                        "description": "Extract strings into the cache during this call. Set \
                                        false to register the project only (build the cache later \
                                        by opening it in Mima)."
                    },
                    "wait_seconds": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 600,
                        "default": 20,
                        "description": "How long to wait for extraction before returning \
                                        status `extracting`. Use 0 to return immediately; the \
                                        cache is still built in the background."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "get_project",
            "title": "Full project translation info",
            "description": "Show complete translation information for one project: string counts, \
                            translated/untranslated totals, percent, character counts, origin \
                            breakdown (machine/edited/adopted), problem tallies, glossary summary, \
                            and a per-file summary table. Use list_files for paginated file stats \
                            and get_file to read the actual strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "include_files": {
                        "type": "boolean",
                        "default": true,
                        "description": "Include the per-file summary array."
                    }
                },
                "required": ["project"],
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
            "name": "list_files",
            "title": "Per-file translation stats",
            "description": "List translation statistics for each source file in a project \
                            (Map001.json, CommonEvents.json, System.json, bookshelf/..., \
                            js/plugins.js). Supports pagination and sorting by name, size, or \
                            number of untranslated strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of file rows to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": 100,
                        "description": "Maximum number of file rows to return."
                    },
                    "sort": {
                        "type": "string",
                        "enum": ["name", "untranslated", "size"],
                        "default": "name",
                        "description": "name = alphabetical, untranslated = most pending first, \
                                        size = most strings first."
                    }
                },
                "required": ["project"],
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
            "name": "get_file",
            "title": "Read strings from one file",
            "description": "Read the strings of one source file with their translations, origin, \
                            problem flags, and 1-based `line` within the file. Supports pagination, \
                            full-text filtering, and an untranslated-only mode. Also returns that \
                            file's statistics. Use the `line` values with translate_strings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "file": {
                        "type": "string",
                        "description": "Source file such as `Map001.json`, `CommonEvents.json`, \
                                        `bookshelf/foo.txt`, or `js/plugins.js`."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of matching strings to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of strings to return."
                    },
                    "untranslated_only": {
                        "type": "boolean",
                        "default": false,
                        "description": "Only return strings with no translation yet."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring to match against the \
                                        source and translation."
                    },
                    "include_keep": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include each string's keep/control-code tokens."
                    }
                },
                "required": ["project", "file"],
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
            "name": "search_strings",
            "title": "Search project strings",
            "description": "Search source text and/or translations across a project (optionally \
                            limited to one file). Returns paginated matches with their 1-based \
                            `line` within the file, source, translation, origin, and problems.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "query": {
                        "type": "string",
                        "description": "Case-insensitive substring to search for."
                    },
                    "fields": {
                        "type": "string",
                        "enum": ["both", "source", "translation"],
                        "default": "both",
                        "description": "Which side to search."
                    },
                    "file": {
                        "type": "string",
                        "description": "Optional source file to restrict the search to."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of matches to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of matches to return."
                    },
                    "include_keep": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include keep/control-code tokens."
                    }
                },
                "required": ["project", "query"],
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
            "name": "get_glossary",
            "title": "Read project glossary",
            "description": "Read the project's glossary of fixed source→target terms (character \
                            names, locations, items), with optional filtering and pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring to match against \
                                        source or target terms."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of entries to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of entries to return."
                    }
                },
                "required": ["project"],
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
