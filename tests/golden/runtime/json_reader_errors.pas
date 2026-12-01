program JsonReaderErrors;

// Syntax errors preserve the reason, exact UTF-16 position, and containing JSON Pointer.
uses System.SysUtils, System.JSON.Types, System.JSON.Readers;

procedure Check(const Name, Text: string; const Options: TJSONParseOptions;
  LargePath: Boolean = False);
begin
  var R := TJsonTextReader.Create(Text, Options);
  var Tokens := 0;
  try
    while R.Read do
      Inc(Tokens);
    WriteLn(Name, ': read ', Tokens);
  except
    on E: EJSONParseException do
      if LargePath then
        WriteLn(Name, ': ', E.ClassName, ': ', Copy(E.Message, 1, Pos(' (path ', E.Message) - 1),
          ' [', E.Line, ':', E.Column, ':', E.Offset, '|', Length(E.Path), ' path units]')
      else
        WriteLn(Name, ': ', E.ClassName, ': ', E.Message, ' [', E.Line, ':', E.Column,
          ':', E.Offset, '|', E.Path, ']');
  end;
end;

begin
  var Options := TJSONParseOptions.Default;
  Check('empty', #9#13#10, Options);
  Check('truncated literal', '[tru', Options);
  Check('truncated value', '{"a": [1,'#13#10, Options);
  Check('truncated colon', '{"a"', Options);
  Check('open string', '{"a":"x', Options);
  Check('open key', '{"x\', Options);
  Check('extra', 'false'#13'[]', Options);
  Check('non-JSON space', '[' + #$00A0 + ']', Options);
  Check('second BOM', #$FEFF#$FEFF'null', Options);
  Check('punctuation', '[+1]', Options);
  Check('fraction without integer', '.5', Options);
  Check('NaN', '[NaN]', Options);
  Check('literal boundary', 'true_x$9', Options);
  Check('single quotes', '[''a'']', Options);
  Check('comment before value', '[/* x */1]', Options);
  Check('comment before key', '{// a}', Options);
  Check('comment after value', '[1/**/]', Options);
  Check('array comma', '{"a":[1 ,'#13#10']}', Options);
  Check('object comma', '{"a":{"b":1, }}', Options);
  Check('bare key', '{foo:1}', Options);
  Check('colon', '[{"x" 1}]', Options);
  Check('array delimiter', '["😀" 1]', Options);
  Check('object delimiter', '{"a":true "b":false}', Options);
  Check('negative sign', '[-]', Options);
  Check('leading zero', '[-01]', Options);
  Check('hex number', '0x1', Options);
  Check('missing fraction', '1.', Options);
  Check('missing exponent', '1e+', Options);
  Check('control', '["a'#10'"]', Options);
  Check('escape', '["\q"]', Options);
  Check('escape outside ASCII', '["\é"]', Options);
  Check('hex digit', '["\u99x0"]', Options);
  Check('truncated unicode escape', '"\u99', Options);
  Check('duplicate', '{"top":{"a\u000a":1,"a\n":2}}', Options);

  Options.StrictUnicode := True;
  Check('high surrogate', '["\uD800x"]', Options);
  Check('low surrogate', '["\uDC00"]', Options);

  Check('depth 512', StringOfChar('[', 512) + StringOfChar(']', 512), Options);
  Check('depth 513', StringOfChar('[', 513), Options, True);
  Options.MaxDepth := 2;
  Check('custom depth', '{"a":[[]]}', Options);

  // Skip must parse and reject discarded input at the same path.
  try
    var R := TJsonTextReader.Create('{"a":[{"x":1,"x":2}]}');
    R.Read;
    R.Read;
    R.Skip;
  except
    on E: EJSONParseException do
      WriteLn('skip: ', E.Message);
  end;
end.
