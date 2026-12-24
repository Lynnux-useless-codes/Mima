/// Loose Ren'Py helper written next to the translation pack. Ren'Py's string
/// table only does exact lookups, so UI text assembled at runtime from
/// translated fragments, `%` format templates, and literal concatenation needs
/// a compositional fallback. This installs one on `StringTranslator.translate`
/// without touching any original script or archive file.
const LANGUAGE_HELPER: &str = r##"

# Runtime helper: Ren'Py's string table only matches complete strings. UI text
# is often assembled at runtime from translated fragments and %-format
# templates, so translate those compositions using the same table.
init 999 python:

    def _mima_install_string_composition():
        import re
        import renpy.translation

        cls = renpy.translation.StringTranslator
        original = cls.translate
        if getattr(original, "_mima_compositional", False):
            return

        fmt_re = re.compile(
            r"%(?:\([^)]+\))?[#0\- +]*(?:\*|\d+)?(?:\.(?:\*|\d+))?[hlL]?([diouxXeEfFgGcrsa%])"
        )

        def has_jp(s):
            for c in s:
                o = ord(c)
                if (0x3000 <= o <= 0x30FF) or (0x3400 <= o <= 0x9FFF) or (0xF900 <= o <= 0xFAFF) or (0xFF00 <= o <= 0xFFEF):
                    return True
            return False

        def needs_jp(s):
            for c in s:
                o = ord(c)
                if 0x3040 <= o <= 0x30FF:
                    if o == 0x30FB:
                        continue
                    return True
                if 0x3400 <= o <= 0x9FFF or 0xF900 <= o <= 0xFAFF:
                    return True
                if 0xFF21 <= o <= 0xFF3A or 0xFF41 <= o <= 0xFF5A:
                    return True
            return False

        def parse_format(template):
            parts = []
            pos = 0
            count = 0
            for m in fmt_re.finditer(template):
                if m.start() < pos:
                    continue
                lit = template[pos:m.start()]
                if lit:
                    parts.append((0, lit, None))
                conv = m.group(1)
                spec = m.group(0)
                pos = m.end()
                if conv == "%":
                    parts.append((0, "%", None))
                    continue
                if "*" in spec:
                    return None
                parts.append((1, spec, conv))
                count += 1
            if pos < len(template):
                lit = template[pos:]
                if lit:
                    parts.append((0, lit, None))
            merged = []
            for kind, val, conv in parts:
                if kind == 0 and merged and merged[-1][0] == 0:
                    merged[-1] = (0, merged[-1][1] + val, None)
                else:
                    merged.append((kind, val, conv))
            if count == 0:
                return None
            return merged

        def make_regex(tokens):
            out = [r"\A"]
            for kind, val, conv in tokens:
                if kind == 0:
                    out.append(re.escape(val))
                elif conv in "diu":
                    out.append(r"(\s*[-+]?\d+)")
                elif conv in "oxX":
                    out.append(r"(\s*(?:[-+]?0[xX])?[0-9a-fA-F]+)")
                elif conv in "eEfFgG":
                    out.append(r"(\s*[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?)")
                elif conv == "c":
                    out.append(r"(.)")
                else:
                    out.append(r"(.*?)")
            out.append(r"\Z")
            return re.compile("".join(out), re.DOTALL)

        def build_state(translations):
            templates = []
            literal_index = {}
            for old, new in list(translations.items()):
                if not isinstance(old, str) or not isinstance(new, str):
                    continue
                if not old or old == new or not has_jp(old):
                    continue
                old_tokens = parse_format(old)
                if old_tokens is not None:
                    new_tokens = parse_format(new)
                    if new_tokens is None:
                        continue
                    old_count = sum(1 for k, _, _ in old_tokens if k == 1)
                    new_count = sum(1 for k, _, _ in new_tokens if k == 1)
                    if old_count != new_count:
                        continue
                    literal_len = sum(len(v) for k, v, _ in old_tokens if k == 0)
                    if literal_len == 0 or not any(v.strip() for k, v, _ in old_tokens if k == 0):
                        continue
                    prefix = old_tokens[0][1] if old_tokens[0][0] == 0 else ""
                    suffix = old_tokens[-1][1] if old_tokens[-1][0] == 0 else ""
                    templates.append({
                        "regex": make_regex(old_tokens),
                        "prefix": prefix,
                        "suffix": suffix,
                        "new_tokens": new_tokens,
                        "literal_len": literal_len,
                        "old_len": len(old),
                    })
                else:
                    literal_index.setdefault(old[0], []).append((old, new))
            templates.sort(key=lambda t: (-t["literal_len"], -t["old_len"]))
            for cands in literal_index.values():
                cands.sort(key=lambda p: -len(p[0]))
            return {
                "templates": templates,
                "literals": literal_index,
                "cache": {},
            }

        def get_state(stl):
            n = len(stl.translations)
            cached = getattr(stl, "_mima_composition_state", None)
            if cached is not None and cached[0] == n:
                return cached[1]
            data = build_state(stl.translations)
            try:
                stl._mima_composition_state = (n, data)
            except Exception:
                pass
            return data

        def lookup_exact(stl, text):
            new = stl.translations.get(text)
            if new is not None and new != text:
                return new
            if "{#" in text:
                notags = re.sub(r"\{\#.*?\}", "", text)
                new = stl.translations.get(notags)
                if new is not None and new != notags:
                    return new
            return None

        def render_template(stl, data, tpl, text, depth, stack):
            if tpl["prefix"] and not text.startswith(tpl["prefix"]):
                return None
            if tpl["suffix"] and not text.endswith(tpl["suffix"]):
                return None
            m = tpl["regex"].match(text)
            if not m:
                return None
            groups = m.groups()
            out = []
            gi = 0
            for kind, val, conv in tpl["new_tokens"]:
                if kind == 0:
                    out.append(val)
                else:
                    if gi >= len(groups):
                        return None
                    v = groups[gi]
                    gi += 1
                    if conv in "sra" and v and has_jp(v):
                        v = translate_text(stl, data, v, depth + 1, stack)
                    out.append(v)
            res = "".join(out)
            return res if res != text else None

        def translate_text(stl, data, text, depth, stack):
            if not isinstance(text, str) or not text or not has_jp(text):
                return text
            exact = lookup_exact(stl, text)
            if exact is not None:
                return exact
            if depth > 8:
                return text
            cache = data["cache"]
            if text in cache:
                return cache[text]
            if text in stack:
                return text
            stack.add(text)
            try:
                for tpl in data["templates"]:
                    res = render_template(stl, data, tpl, text, depth, stack)
                    if res is not None:
                        cache[text] = res
                        return res
                res = segment_literals(stl, data, text, depth, stack)
                if res != text:
                    cache[text] = res
                    return res
            finally:
                stack.discard(text)
            cache[text] = text
            return text

        def segment_literals(stl, data, text, depth, stack):
            matches = []
            i = 0
            n = len(text)
            templates = data["templates"]
            literals = data["literals"]
            while i < n:
                rest = text[i:]
                hit = None
                for tpl in templates:
                    if tpl["prefix"] and not rest.startswith(tpl["prefix"]):
                        continue
                    if tpl["suffix"] and not rest.endswith(tpl["suffix"]):
                        continue
                    res = render_template(stl, data, tpl, rest, depth, stack)
                    if res is not None:
                        hit = (i, n, res)
                        break
                if hit is not None:
                    matches.append(hit)
                    break
                cands = literals.get(text[i])
                matched = None
                if cands:
                    for old, new in cands:
                        if text.startswith(old, i):
                            matched = (i, i + len(old), new)
                            break
                if matched is not None:
                    matches.append(matched)
                    i = matched[1]
                else:
                    i += 1
            if not matches:
                return text
            out = []
            last = 0
            for start, end, new in matches:
                gap = text[last:start]
                if gap:
                    gap_res = translate_text(stl, data, gap, depth + 1, stack)
                    if gap_res == gap:
                        if needs_jp(gap):
                            return text
                        out.append(gap)
                    else:
                        out.append(gap_res)
                out.append(new)
                last = end
            tail = text[last:]
            if tail:
                tail_res = translate_text(stl, data, tail, depth + 1, stack)
                if tail_res == tail:
                    if needs_jp(tail):
                        return text
                    out.append(tail)
                else:
                    out.append(tail_res)
            res = "".join(out)
            return res if res != text else text

        def composed_translate(self, old):
            result = original(self, old)
            if not isinstance(old, str) or not old or result != old:
                return result
            try:
                data = get_state(self)
                return translate_text(self, data, old, 0, set())
            except Exception:
                return result

        composed_translate._mima_compositional = True
        cls.translate = composed_translate


    _mima_install_string_composition()
"##;

