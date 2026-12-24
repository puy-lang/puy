program TemplatesUserFilters;

// Filters written in Pascal (docs/spec/stdlib/Puy.Templates/README.md 5.4).

uses
  Puy.Templates, System.SysUtils;

begin
  var E := TTemplateEngine.Create;
  E.RegisterFilter(
    'em',
    function(const V: TValue): TValue
    begin
      Result := TTemplate.MarkSafe('<em>' + TTemplate.EscapeHtml(TTemplate.ToText(V)) + '</em>');
    end
  );
  E.RegisterFilter(
    'times',
    function(const V, Arg: TValue): TValue
    begin
      Result := V.AsInteger * Arg.AsInteger;
    end
  );
  E.RegisterFilter(
    'wrap',
    function(const V, Arg: TValue): TValue
    begin
      // A safe string and a constant come as plain strings
      if Arg.IsEmpty then
        Result := '<' + V.AsString + '>'
      else
        Result := Arg.AsString + V.AsString + Arg.AsString;
    end,
    False
  );
  WriteLn(E.Parse('{{ m|em }}{{ n|times:3|add:1 }} {{ m|wrap }} {{ "a"|safe|wrap:"*" }}')
      .Render(['m', '*x* <b>', 'n', 5]));

  // The items of a list come as plain strings too
  E.RegisterFilter(
    'head',
    function(const V: TValue): TValue
    begin
      Result := V.GetArrayElement(0).AsString;
    end
  );
  var L0: TArray<string> := ['<a>', 'b'];
  WriteLn(E.Parse('{{ l|safeseq|head }} {{ l|safeseq|slice:"1:"|head }}').Render(['l', L0]));

  // A user's filter takes the place of a built-in one, also in templates read before
  var L := TTemplateMemoryLoader.Create.Add('t', '{{ "a"|upper }}');
  E := TTemplateEngine.Create([L]);
  Write(E.Render('t', []));
  E.RegisterFilter('upper', function(const V: TValue): TValue begin Result := 'mine'; end);
  WriteLn(' ', E.Render('t', []));

  var Sources: TArray<string> := ['{{ 1|times }}', '{{ 1|markdown:2 }}'];
  for var S in Sources do
    try
      E.RegisterFilter('markdown', function(const V: TValue): TValue begin Result := V; end);
      E.RegisterFilter('times', function(const V, A: TValue): TValue begin Result := V; end);
      E.Parse(S);
    except
      on X: ETemplateSyntaxError do
        WriteLn(X.Message);
    end;
  var Names: TArray<string> := ['', 'a b'];
  for var Name in Names do
    try
      E.RegisterFilter(Name, function(const V: TValue): TValue begin Result := V; end);
    except
      on X: EArgumentException do
        WriteLn(X.Message);
    end;
  // The exception of a filter reaches the caller as it is
  E.RegisterFilter('fail', function(const V: TValue): TValue begin raise EInvalidOperation.Create('no'); end);
  try
    E.Parse('{{ 1|fail }}').Render;
  except
    on X: EInvalidOperation do
      WriteLn(X.ClassName, ' ', X.Message);
  end;
end.
