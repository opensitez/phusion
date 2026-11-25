/// Map a ColdFusion built-in function name and its PHP argument strings to a PHP expression.
///
/// Returns `None` when the function is not in the mapping table (caller should emit
/// an UNMAPPED comment and an E003 diagnostic).
pub fn map_function(name: &str, args: &[String]) -> Option<String> {
    let upper = name.to_uppercase();
    let result = match upper.as_str() {
        // ─── Array Functions ──────────────────────────────────────────────────
        "ARRAYNEW" => {
            // ArrayNew(1) → ArrayObject list (n-dimensional beyond 1 is a stub)
            if args.get(0).map(|a| a.trim()) == Some("1") {
                "new \\ArrayObject([])".to_string()
            } else {
                format!("/* ArrayNew({}) stub */ new \\ArrayObject([])", args.join(", "))
            }
        }
        "ARRAYAPPEND" => {
            if args.len() > 2 {
                format!(
                    "__cf_array_append({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_array_append({}, {})", get(args, 0), get(args, 1))
            }
        }
        "ARRAYPREPEND" => format!("__cf_array_prepend({}, {})", get(args, 0), get(args, 1)),
        "ARRAYLEN" | "ARRAYLENGTH" => format!("count({})", get(args, 0)),
        "ARRAYISEMPTY" => format!("(count({}) === 0)", get(args, 0)),
        "ARRAYDELETEAT" => {
            format!("__cf_array_delete_at({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYDELETE" => format!("__cf_array_delete({}, {})", get(args, 0), get(args, 1)),
        "ARRAYDELETENOCASE" => {
            format!("__cf_array_delete({}, {}, true)", get(args, 0), get(args, 1))
        }
        "ARRAYFIND" => format!(
            "((($__i = array_search({}, __cf_as_array({}), true)) === false) ? 0 : $__i + 1)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYFINDNOCASE" => format!(
            "((($__i = array_search(strtolower({}), array_map('strtolower', __cf_as_array({})))) === false) ? 0 : $__i + 1)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYSORT" => {
            if args.len() > 2 {
                format!(
                    "__cf_array_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("__cf_array_sort({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_array_sort({})", get(args, 0))
            }
        }
        "ARRAYTOLIST" => {
            let delim = if args.len() > 1 {
                get(args, 1)
            } else {
                "\",\"".to_string()
            };
            format!("implode({}, __cf_as_array({}))", delim, get(args, 0))
        }
        "ARRAYINSERTAT" => {
            format!(
                "__cf_array_insert_at({}, {}, {})",
                get(args, 0),
                get(args, 1),
                get(args, 2)
            )
        }
        "ARRAYSLICE" => {
            if args.len() > 2 {
                format!(
                    "__cf_array_slice({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_array_slice({}, {})", get(args, 0), get(args, 1))
            }
        }
        "ARRAYCONTAINS" => format!(
            "in_array({}, __cf_as_array({}), true)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYCONTAINSNOCASE" => {
            format!("__cf_array_contains_nocase({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYCLEAR" => format!("{} = new \\ArrayObject([])", get(args, 0)),
        "ARRAYAVG" => format!(
            "(array_sum(__cf_as_array({0})) / count({0}))",
            get(args, 0)
        ),
        "ARRAYSUM" => format!("array_sum(__cf_as_array({}))", get(args, 0)),
        "ARRAYMIN" => format!("min(__cf_as_array({}))", get(args, 0)),
        "ARRAYMAX" => format!("max(__cf_as_array({}))", get(args, 0)),
        "ARRAYREVERSE" => format!(
            "new \\ArrayObject(array_reverse(__cf_as_array({})))",
            get(args, 0)
        ),
        "ARRAYRESIZE" => format!("__cf_array_resize({}, {})", get(args, 0), get(args, 1)),
        "ARRAYSET" => {
            // ArraySet(array, start, end, value) — inclusive 1-based range
            format!(
                "__cf_array_set({}, {}, {}, {})",
                get(args, 0),
                get(args, 1),
                get(args, 2),
                get(args, 3)
            )
        }
        "ARRAYSWAP" => {
            format!(
                "__cf_array_swap({}, {}, {})",
                get(args, 0),
                get(args, 1),
                get(args, 2)
            )
        }
        "ARRAYEACH" => format!("__cf_array_each({}, {})", get(args, 0), get(args, 1)),

        // ─── String Functions ─────────────────────────────────────────────────
        "LEN" | "LENGTH" => format!("strlen({})", get(args, 0)),
        "LEFT" => format!("substr({}, 0, {})", get(args, 0), get(args, 1)),
        "RIGHT" => format!("substr({}, -{})", get(args, 0), get(args, 1)),
        "MID" => {
            // Mid(str, start, len) — CF is 1-based
            format!("substr({}, {} - 1, {})", get(args, 0), get(args, 1), get(args, 2))
        }
        "TRIM" => format!("trim({})", get(args, 0)),
        "LTRIM" => format!("ltrim({})", get(args, 0)),
        "RTRIM" => format!("rtrim({})", get(args, 0)),
        "UCASE" => format!("strtoupper(__cf_str({}))", get(args, 0)),
        "LCASE" => format!("strtolower(__cf_str({}))", get(args, 0)),
        "FIND" => {
            if args.len() > 2 {
                format!(
                    "__cf_find({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_find({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FINDNOCASE" => {
            if args.len() > 2 {
                format!(
                    "__cf_find_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_find_nocase({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FINDONEOF" => {
            if args.len() > 2 {
                format!(
                    "__cf_find_oneof({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_find_oneof({}, {})", get(args, 0), get(args, 1))
            }
        }
        "REPLACE" => {
            if args.len() > 3 {
                format!(
                    "__cf_replace({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "__cf_replace({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REPLACENOCASE" => {
            if args.len() > 3 {
                format!(
                    "__cf_replace_nocase({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "__cf_replace_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REPLACELIST" => {
            format!(
                "__cf_replace_list({}, {}, {})",
                get(args, 0),
                get(args, 1),
                get(args, 2)
            )
        }
        "REFIND" => {
            if args.len() > 2 {
                format!(
                    "__cf_refind({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_refind({}, {})", get(args, 0), get(args, 1))
            }
        }
        "REFINDNOCASE" => {
            if args.len() > 2 {
                format!(
                    "__cf_refind({}, {}, {}, true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_refind({}, {}, 1, true)", get(args, 0), get(args, 1))
            }
        }
        "REREPLACE" => {
            if args.len() > 3 {
                format!(
                    "__cf_rereplace({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "__cf_rereplace({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REREPLACENOCASE" => {
            if args.len() > 3 {
                format!(
                    "__cf_rereplace({}, {}, {}, {}, true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "__cf_rereplace({}, {}, {}, 'all', true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REMATCH" => format!("__cf_rematch({}, {})", get(args, 0), get(args, 1)),
        "REMATCHNOCASE" => format!("__cf_rematch({}, {}, true)", get(args, 0), get(args, 1)),
        "SPANEXCLUDING" => format!("__cf_span_excluding({}, {})", get(args, 0), get(args, 1)),
        "SPANINCLUDING" => format!("__cf_span_including({}, {})", get(args, 0), get(args, 1)),
        "REVERSE" => format!("strrev({})", get(args, 0)),
        "REPEATSTRING" => format!("str_repeat({}, {})", get(args, 0), get(args, 1)),
        "STRIPCR" => format!("str_replace(\"\\r\", \"\", {})", get(args, 0)),
        "HTMLEDITFORMAT" => format!("htmlspecialchars({})", get(args, 0)),
        "HTMLCODEFORMAT" => format!("'<pre>' . htmlspecialchars({}) . '</pre>'", get(args, 0)),
        "URLENCODEDFORMAT" | "URLENCODE" => format!("urlencode({})", get(args, 0)),
        "ASC" => format!("ord({})", get(args, 0)),
        "CHR" => format!("chr({})", get(args, 0)),
        "COMPARE" => format!("strcmp({}, {})", get(args, 0), get(args, 1)),
        "COMPARENOCASE" => format!("strcasecmp({}, {})", get(args, 0), get(args, 1)),
        "PARAGRAPHFORMAT" => format!("nl2br({})", get(args, 0)),
        "WRAP" => format!("wordwrap({}, {}, PHP_EOL, true)", get(args, 0), get(args, 1)),
        "TOSTRING" | "CSTR" => format!("strval({})", get(args, 0)),
        "STRINGLEN" => format!("strlen({})", get(args, 0)),
        "NUMBERFORMAT" => {
            if args.len() > 1 {
                format!("__cf_number_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_number_format({})", get(args, 0))
            }
        }
        "PRECISIONEVALUATE" => format!("__cf_precision_evaluate({})", get(args, 0)),
        "ISVALID" => format!("__cf_is_valid({}, {})", get(args, 0), get(args, 1)),
        "CREATEUUID" => "strtoupper(sprintf('%04X%04X-%04X-%04X-%04X-%04X%04X%04X', random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0x0fff) | 0x4000, random_int(0, 0x3fff) | 0x8000, random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff)))".to_string(),
        "BINARYENCODE" => {
            let enc = get(args, 1).to_lowercase();
            if enc.contains("hex") {
                format!("bin2hex({})", get(args, 0))
            } else {
                format!("base64_encode({})", get(args, 0))
            }
        }
        "BINARYDECODE" => {
            let enc = get(args, 1).to_lowercase();
            if enc.contains("hex") {
                format!("hex2bin({})", get(args, 0))
            } else {
                format!("base64_decode({})", get(args, 0))
            }
        }
        "ISBINARY" => format!("is_string({})", get(args, 0)),
        "CHARSETENCODE" => format!("{}", get(args, 0)),
        "CHARSETDECODE" => format!("{}", get(args, 0)),
        "DOLLARFORMAT" => format!("'$' . number_format({}, 2)", get(args, 0)),
        "DECIMALFORMAT" => format!("number_format({}, 2)", get(args, 0)),
        "FORMATBASEN" => format!("base_convert({}, 10, {})", get(args, 0), get(args, 1)),
        "INPUTBASEN" => format!("base_convert({}, {}, 10)", get(args, 0), get(args, 1)),
        "JSFORMAT" | "JSSTRINGFORMAT" => format!("addslashes({})", get(args, 0)),

        // ─── Number Functions ─────────────────────────────────────────────────
        "ABS" => format!("abs({})", get(args, 0)),
        "CEILING" => format!("ceil({})", get(args, 0)),
        "FLOOR" => format!("floor({})", get(args, 0)),
        "ROUND" => {
            if args.len() > 1 {
                format!("round({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("round({})", get(args, 0))
            }
        }
        // CF Int() floors; Fix() truncates toward zero
        "INT" => format!("(int)floor({})", get(args, 0)),
        "FIX" => format!("(int)({})", get(args, 0)),
        "SQR" | "SQRT" => format!("sqrt({})", get(args, 0)),
        "LOG" => format!("log({})", get(args, 0)),
        "LOG10" => format!("log10({})", get(args, 0)),
        "EXP" => format!("exp({})", get(args, 0)),
        "MAX" => format!("max({}, {})", get(args, 0), get(args, 1)),
        "MIN" => format!("min({}, {})", get(args, 0), get(args, 1)),
        "PI" => "M_PI".to_string(),
        "RAND" | "RND" => {
            if args.len() >= 2 {
                format!("rand({}, {})", get(args, 0), get(args, 1))
            } else {
                "rand()".to_string()
            }
        }
        "RANDOMIZE" => format!("srand({})", get(args, 0)),
        "VAL" => format!("floatval({})", get(args, 0)),
        "SIN" => format!("sin({})", get(args, 0)),
        "COS" => format!("cos({})", get(args, 0)),
        "TAN" => format!("tan({})", get(args, 0)),
        "ATAN" | "ATN" => format!("atan({})", get(args, 0)),
        "BITAND" => format!("({} & {})", get(args, 0), get(args, 1)),
        "BITOR" => format!("({} | {})", get(args, 0), get(args, 1)),
        "BITXOR" => format!("({} ^ {})", get(args, 0), get(args, 1)),
        "BITNOT" => format!("(~{})", get(args, 0)),
        "BITSHIFTLEFT" => format!("({} << {})", get(args, 0), get(args, 1)),
        "BITSHIFTRIGHT" => format!("({} >> {})", get(args, 0), get(args, 1)),

        // ─── Date Functions ───────────────────────────────────────────────────
        "NOW" => "new \\DateTime()".to_string(),
        "DATE" => "date('Y-m-d')".to_string(),
        "TIME" => "date('H:i:s')".to_string(),
        "YEAR" => format!("(int)__cf_dt({})->format('Y')", get(args, 0)),
        "MONTH" => format!("(int)__cf_dt({})->format('m')", get(args, 0)),
        "DAY" => format!("(int)__cf_dt({})->format('d')", get(args, 0)),
        "HOUR" => format!("(int)__cf_dt({})->format('H')", get(args, 0)),
        "MINUTE" => format!("(int)__cf_dt({})->format('i')", get(args, 0)),
        "SECOND" => format!("(int)__cf_dt({})->format('s')", get(args, 0)),
        "DAYSINMONTH" => format!("(int)__cf_dt({})->format('t')", get(args, 0)),
        "DATEADD" => format!("__cf_date_add({}, {}, {})", get(args, 0), get(args, 1), get(args, 2)),
        "DATEDIFF" => format!("__cf_date_diff({}, {}, {})", get(args, 0), get(args, 1), get(args, 2)),
        "DATEFORMAT" => {
            if args.len() > 1 {
                format!("__cf_date_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_date_format({})", get(args, 0))
            }
        }
        "TIMEFORMAT" => format!("__cf_dt({})->format('H:i:s')", get(args, 0)),
        "ISDATE" => format!("__cf_is_date({})", get(args, 0)),
        "PARSEDATETIME" => format!("__cf_dt({})", get(args, 0)),
        "CREATEDATETIME" => {
            if args.len() >= 6 {
                format!(
                    "(new \\DateTime(sprintf('%04d-%02d-%02d %02d:%02d:%02d', {}, {}, {}, {}, {}, {})))",
                    get(args, 0), get(args, 1), get(args, 2), get(args, 3), get(args, 4), get(args, 5)
                )
            } else {
                format!("__cf_dt({})", get(args, 0))
            }
        }
        "CREATEDATE" => format!(
            "(new \\DateTime(sprintf('%04d-%02d-%02d', {}, {}, {})))",
            get(args, 0), get(args, 1), get(args, 2)
        ),
        "JAVACAST" => {
            // javacast("null", "") → null; other types fall through as value
            let ty = get(args, 0);
            if ty.contains("null") {
                "null".to_string()
            } else {
                get(args, 1)
            }
        }
        "CREATETIMESPAN" => {
            // CreateTimeSpan(days, hours, minutes, seconds) → seconds
            format!(
                "({} * 86400 + {} * 3600 + {} * 60 + {})",
                get(args, 0), get(args, 1), get(args, 2), get(args, 3)
            )
        }

        // ─── List Functions ───────────────────────────────────────────────────
        "LISTAPPEND" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            format!("implode({1}, array_merge(explode({1}, {0}), [{2}]))", get(args, 0), delim, get(args, 1))
        }
        "LISTLEN" | "LISTLENGTH" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("count(explode({}, {}))", delim, get(args, 0))
        }
        "LISTGETAT" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            // CF is 1-based
            format!("explode({}, {})[{} - 1]", delim, get(args, 0), get(args, 1))
        }
        "LISTFIND" => {
            if args.len() > 2 {
                format!(
                    "__cf_list_find({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_list_find({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTFINDNOCASE" => {
            if args.len() > 2 {
                format!(
                    "__cf_list_find({}, {}, {}, true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "__cf_list_find({}, {}, ',', true)",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "LISTCONTAINS" => {
            if args.len() > 2 {
                format!(
                    "__cf_list_contains({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_list_contains({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTPREPEND" => {
            if args.len() > 2 {
                format!(
                    "__cf_list_prepend({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_list_prepend({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTSETAT" => {
            if args.len() > 3 {
                format!(
                    "__cf_list_set_at({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "__cf_list_set_at({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "LISTQUALIFY" => {
            if args.len() > 2 {
                format!(
                    "__cf_list_qualify({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("__cf_list_qualify({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTSORT" => {
            if args.len() > 3 {
                format!(
                    "__cf_list_sort({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "__cf_list_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("__cf_list_sort({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_list_sort({})", get(args, 0))
            }
        }
        "LISTTOARRAY" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            // Third arg includeEmptyFields: default false in CF (skip empties)
            if args.len() > 2 {
                format!(
                    "(({}) ? explode({}, {}) : array_values(array_filter(explode({}, {}), function($__p) {{ return $__p !== ''; }})))",
                    get(args, 2),
                    delim,
                    get(args, 0),
                    delim,
                    get(args, 0)
                )
            } else {
                format!(
                    "array_values(array_filter(explode({}, {}), function($__p) {{ return $__p !== ''; }}))",
                    delim,
                    get(args, 0)
                )
            }
        }
        "LISTFIRST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("explode({}, {})[0]", delim, get(args, 0))
        }
        "LISTLAST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("end(explode({}, {}))", delim, get(args, 0))
        }
        "LISTREST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_slice(explode({1}, {0}), 1))", get(args, 0), delim)
        }
        "LISTCHANGEDELIMS" => {
            // ListChangeDelims(list, newDelim [, oldDelim = ","])
            let old = if args.len() > 2 {
                get(args, 2)
            } else {
                "\",\"".to_string()
            };
            format!("str_replace({}, {}, {})", old, get(args, 1), get(args, 0))
        }
        "LISTDELETEAT" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            format!(
                "(function($__list, $__pos, $__d) {{ $__a = explode($__d, $__list); array_splice($__a, ((int)$__pos) - 1, 1); return implode($__d, $__a); }})({}, {}, {})",
                get(args, 0),
                get(args, 1),
                delim
            )
        }
        "LISTREMOVEDUPLICATES" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_unique(explode({1}, {0})))", get(args, 0), delim)
        }

        // ─── Struct Functions ─────────────────────────────────────────────────
        "STRUCTNEW" => "new \\CfStruct([])".to_string(),
        // ─── Query Functions ──────────────────────────────────────────────────
        "QUERYEXECUTE" => {
            if args.len() >= 3 {
                format!(
                    "__cf_query_execute({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!("__cf_query_execute({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_query_execute({})", get(args, 0))
            }
        }
        "QUERYNEW" => {
            if args.len() >= 3 {
                format!(
                    "__cf_query_new({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!("__cf_query_new({}, {})", get(args, 0), get(args, 1))
            } else if args.len() == 1 {
                format!("__cf_query_new({})", get(args, 0))
            } else {
                "__cf_query_new('')".to_string()
            }
        }
        "QUERYADDROW" => {
            if args.len() > 1 {
                format!("__cf_query_add_row({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("__cf_query_add_row({})", get(args, 0))
            }
        }
        "QUERYSETCELL" => format!(
            "__cf_query_set_cell({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            if args.len() > 3 {
                get(args, 3)
            } else {
                "1".to_string()
            }
        ),
        "QUERYGETCELL" | "QUERYCELL" => format!(
            "__cf_query_get_cell({}, {}, {})",
            get(args, 0),
            get(args, 1),
            if args.len() > 2 {
                get(args, 2)
            } else {
                "1".to_string()
            }
        ),
        "QUERYRECORDCOUNT" => format!("__cf_query_record_count({})", get(args, 0)),
        "QUERYCOLUMNLIST" => format!("__cf_query_column_list({})", get(args, 0)),
        "QUERYCOLUMNEXISTS" => {
            format!(
                "__cf_query_column_exists({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYADDCOLUMN" => {
            if args.len() >= 4 {
                format!(
                    "__cf_query_add_column({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() == 3 {
                format!(
                    "__cf_query_add_column({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "__cf_query_add_column({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "QUERYDELETEROW" => {
            format!(
                "__cf_query_delete_row({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYCLEAR" => format!("__cf_query_clear({})", get(args, 0)),
        "QUERYCOLUMNDATA" => {
            format!(
                "__cf_query_column_data({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYROWDATA" => {
            format!(
                "__cf_query_row_data({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "STRUCTINSERT" => format!("{0}[{1}] = {2}", get(args, 0), get(args, 1), get(args, 2)),
        "STRUCTDELETE" => format!("__cf_struct_delete({0}, {1})", get(args, 0), get(args, 1)),
        "STRUCTFIND" => format!("{0}[__cf_i({1})]", get(args, 0), get(args, 1)),
        "STRUCTKEYEXISTS" | "STRUCTHASKEY" => format!(
            "(function($__s, $__k) {{ $__k = is_string($__k) ? strtolower($__k) : $__k; foreach ($__s as $__sk => $__sv) {{ if ((is_string($__sk) && strcasecmp($__sk, (string)$__k) === 0) || $__sk === $__k) return true; }} return false; }})({0}, {1})",
            get(args, 0),
            get(args, 1)
        ),
        "STRUCTKEYLIST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({}, array_keys({}))", delim, get(args, 0))
        }
        "STRUCTKEYARRAY" => format!("array_keys({})", get(args, 0)),
        "STRUCTCOUNT" => format!("count({})", get(args, 0)),
        "STRUCTCOPY" => format!("{} /* shallow copy */", get(args, 0)),
        "STRUCTISEMPTY" => format!("empty({})", get(args, 0)),
        "STRUCTUPDATE" => format!("{0}[{1}] = {2}", get(args, 0), get(args, 1), get(args, 2)),
        "STRUCTAPPEND" => format!("array_merge({}, {})", get(args, 0), get(args, 1)),
        "DUPLICATE" => format!("unserialize(serialize({})) /* deep copy */", get(args, 0)),

        // ─── Type-Check Functions ─────────────────────────────────────────────
        "ISARRAY" => format!("__cf_is_list({})", get(args, 0)),
        "ISSTRUCT" => format!(
            "({0} instanceof \\CfStruct || (is_array({0}) && !array_is_list({0})) || ({0} instanceof \\ArrayObject && !({0} instanceof \\CfStruct) && !array_is_list({0}->getArrayCopy())) || {0} instanceof \\stdClass)",
            get(args, 0)
        ),
        "ISNUMERIC" => format!("is_numeric({})", get(args, 0)),
        "ISBOOLEAN" => format!("is_bool({}) /* CF boolean stub */", get(args, 0)),
        "ISSIMPLEVALUE" => format!("(!is_array({}) && !is_object({}))", get(args, 0), get(args, 0)),
        "ISDEFINED" => {
            let arg = get(args, 0);
            let trimmed = arg.trim();
            if (trimmed.starts_with('"') && trimmed.ends_with('"'))
                || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
            {
                let var_name = &trimmed[1..trimmed.len() - 1];
                if var_name.contains('.') {
                    let mut parts = var_name.split('.');
                    let root = parts.next().unwrap_or("").to_lowercase();
                    if root == "variables" {
                        let rest: String = parts
                            .map(|p| format!("['{}']", p.to_lowercase()))
                            .collect();
                        format!("isset($variables{})", rest)
                    } else {
                        let rest: String = parts
                            .map(|p| format!("['{}']", p.to_lowercase()))
                            .collect();
                        format!("isset(${}{})", root, rest)
                    }
                } else {
                    format!("isset(${})", var_name.to_lowercase())
                }
            } else {
                format!("isset(${{{}}})", arg)
            }
        }
        "ISNULL" => format!("is_null({})", get(args, 0)),
        "ISOBJECT" => format!("is_object({})", get(args, 0)),
        "ISQUERY" => format!("__cf_is_query({})", get(args, 0)),
        "ISCUSTOMFUNCTION" => format!("is_callable({})", get(args, 0)),
        "TYPEOF" => format!("gettype({})", get(args, 0)),
        "ISINSTANCE" | "ISINSTANCEOF" => format!("({} instanceof {})", get(args, 0), get(args, 1)),
        "GETAPPLICATIONSETTINGS" => "__cf_get_application_settings()".to_string(),

        // ─── Object / Component ────────────────────────────────────────────────
        "CREATEOBJECT" => {
            // createObject("component", "pkg.Name") [, ctor args...]
            if args.is_empty() {
                "__cf_create_object(null)".to_string()
            } else if args.len() == 1 {
                format!("__cf_create_object({})", get(args, 0))
            } else {
                let rest: Vec<String> = args.iter().skip(2).cloned().collect();
                if rest.is_empty() {
                    format!(
                        "__cf_create_object({}, {})",
                        get(args, 0),
                        get(args, 1)
                    )
                } else {
                    format!(
                        "__cf_create_object({}, {}, {})",
                        get(args, 0),
                        get(args, 1),
                        rest.join(", ")
                    )
                }
            }
        }

        // ─── Utility Functions ────────────────────────────────────────────────
        "WRITELOG" => format!("error_log({})", get(args, 0)),
        "WRITEOUTPUT" => format!("__cf_write_output({})", get(args, 0)),
        "SERIALIZEJSON" => format!("json_encode({})", get(args, 0)),
        "DESERIALIZEJSON" => format!("json_decode({}, true)", get(args, 0)),
        "TOBASE64" => format!("base64_encode({})", get(args, 0)),
        "TOBINARY" => format!("base64_decode({})", get(args, 0)),
        "HASH" => format!("hash({}, {})", get(args, 1), get(args, 0)),
        "ENCRYPT" | "DECRYPT" => format!("/* {} stub — use openssl_encrypt/decrypt */ null", upper),
        "GENERATETOKEN" => "bin2hex(random_bytes(32))".to_string(),
        "SLEEP" => format!("usleep({} * 1000)", get(args, 0)),
        "GETMETRICDATA" | "GETAPPLICATIONSETTINGS" => {
            format!("/* {} — no PHP equivalent */ []", upper)
        }

        // Not found
        _ => return None,
    };

    Some(result)
}

/// Returns true when `name` is a known CF built-in function that has no PHP mapping.
pub fn is_known_unmapped_builtin(name: &str) -> bool {
    matches!(
        name.to_uppercase().as_str(),
        "GETTOKEN"
            | "DAYOFWEEK"
            | "DAYOFYEAR"
            | "WEEKOFYEAR"
            | "GETTIMEZONEINFO"
            | "DATEPART"
            | "LISTVALUECOUNT"
            | "STRUCTFINDKEY"
            | "STRUCTFINDVALUE"
    )
}

/// Get the nth argument string, returning `"null"` if out of bounds.
fn get(args: &[String], i: usize) -> String {
    args.get(i).cloned().unwrap_or_else(|| "null".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_append() {
        let r = map_function("ArrayAppend", &["$arr".to_string(), "$val".to_string()]);
        assert_eq!(r, Some("__cf_array_append($arr, $val)".to_string()));
    }

    #[test]
    fn array_len() {
        let r = map_function("ArrayLen", &["$arr".to_string()]);
        assert_eq!(r, Some("count($arr)".to_string()));
    }

    #[test]
    fn ucase() {
        let r = map_function("UCase", &["$s".to_string()]);
        assert_eq!(r, Some("strtoupper($s)".to_string()));
    }

    #[test]
    fn mid_1based() {
        let r = map_function("Mid", &["$s".to_string(), "3".to_string(), "5".to_string()]);
        assert_eq!(r, Some("substr($s, 3 - 1, 5)".to_string()));
    }

    #[test]
    fn unmapped_returns_none() {
        assert!(map_function("SomeObscureFunction", &[]).is_none());
    }

    #[test]
    fn determinism() {
        let args = vec!["$a".to_string(), "$b".to_string()];
        assert_eq!(map_function("Max", &args), map_function("Max", &args));
    }

    #[test]
    fn case_insensitive() {
        let args = vec!["$arr".to_string()];
        assert_eq!(map_function("arraylen", &args), map_function("ARRAYLEN", &args));
    }
}
