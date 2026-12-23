"""Assertions for the current Rune CodeEditor query surface."""


def sql_textbox(tree):
    fields = [
        node for node in tree["elements"]
        if node.get("role") == "textbox"
        and node.get("label") == "SQL"
        and "/query-code-editor/" in node.get("path", "")
        and not node.get("exiting")
    ]
    if len(fields) != 1:
        raise AssertionError(f"expected one mounted SQL textbox, found {len(fields)}")
    return fields[0]


def sql_document(tree):
    return sql_textbox(tree).get("text", "")


def sql_selection(tree):
    field = sql_textbox(tree)
    bounds = field.get("selection")
    if not bounds or bounds[0] == bounds[1]:
        return []
    raw = field.get("text", "").encode("utf-8")
    start, end = sorted(bounds)
    if start < 0 or end > len(raw):
        raise AssertionError("SQL selection bounds exceed the UTF-8 document")
    line = raw[:start].count(b"\n")
    pieces = raw[start:end].decode("utf-8").split("\n")
    return [(line + offset, text) for offset, text in enumerate(pieces) if text]


def expect_sql_document(test_case, tree, expected):
    test_case.assertEqual(sql_document(tree), expected)


def sql_textbox_focused(tree):
    return bool(sql_textbox(tree).get("focused"))
