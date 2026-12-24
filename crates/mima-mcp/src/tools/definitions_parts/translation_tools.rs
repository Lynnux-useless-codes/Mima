fn definitions_translation_tools() -> Vec<Value> {
    match json!([
        {
            "name": "translate_project",
            "title": "Translate a whole project",
            "description": "Start a background translation of a project using the configured AI \
                            provider (Ollama, OpenCode or Claude), model, prompt, and glossary. By default \
                            only untranslated strings are sent; set only_untranslated=false to \
                            retranslate everything. Returns a job id immediately; poll \
                            translation_status. Only one translation job can run at a time, and \
                            progress is saved after every batch.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "only_untranslated": {
                        "type": "boolean",
                        "default": true,
                        "description": "Skip strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model, such as tone or \
                                        style guidance."
                    }
                },
                "required": ["project"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translate_files",
            "title": "Translate one or more files",
            "description": "Start a background translation of one or more source files in a project \
                            (for example Actors.json, Items.json, System.json). By default only \
                            untranslated strings are sent. Returns a job id; poll \
                            translation_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Source file names such as `Actors.json`, `Map001.json`, or \
                                        `bookshelf/lore.txt`."
                    },
                    "only_untranslated": {
                        "type": "boolean",
                        "default": true,
                        "description": "Skip strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model."
                    }
                },
                "required": ["project", "files"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translate_strings",
            "title": "Translate selected strings in a file",
            "description": "Start a background translation of selected strings in one file. Select \
                            by 1-based line numbers within that file's string list (the `line` \
                            field returned by get_file/search_strings) and/or exact string keys. \
                            Line ranges use the form `\"5-9\"`. Example: file=Actors.json, \
                            lines=[\"5-9\",\"12\"] translates lines 5 through 9 and line 12. \
                            Returns a job id; poll translation_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": PROJECT_ARG },
                    "file": {
                        "type": "string",
                        "description": "Source file containing the strings, such as `Actors.json`."
                    },
                    "lines": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "1-based line numbers or ranges, e.g. [\"5-9\", \"12\"]."
                    },
                    "keys": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Exact string keys from get_file, as an alternative to lines."
                    },
                    "skip_translated": {
                        "type": "boolean",
                        "default": false,
                        "description": "Skip selected strings that already have a translation."
                    },
                    "instruction": {
                        "type": "string",
                        "description": "Optional extra instruction for the model."
                    }
                },
                "required": ["project", "file"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "translation_status",
            "title": "Translation job status",
            "description": "Show the current (or most recent) translation job: status, processed and \
                            translated counts, failures, current file, elapsed time, and problems. \
                            Omit `job` to query the current job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job": {
                        "type": "string",
                        "description": "Optional job id returned by a translate_* tool."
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
            "name": "translation_cancel",
            "title": "Cancel a translation job",
            "description": "Ask the current translation job to stop after the in-flight batch. \
                            Already translated strings stay saved.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job": {
                        "type": "string",
                        "description": "Optional job id; the current job is used when omitted."
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        }
    ]) {
        Value::Array(items) => items,
        _ => Vec::new(),
    }
}
