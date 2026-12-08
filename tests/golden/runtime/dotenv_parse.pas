program DotEnvParse;

// .env syntax preserves literal text, its first key order, and precise parse error positions.
uses System.SysUtils, Puy.DotEnv;

procedure ShowError(const Text: string);
begin
  try
    TDotEnv.Parse(Text);
    WriteLn('no error');
  except
    on E: EDotEnvParseError do
      WriteLn(E.Line, ':', E.Column, ' ', E.Message);
  end;
end;

function Visible(const Text: string): string;
begin
  Result := Text.Replace('\', '\\').Replace(#13, '\r').Replace(#10, '\n')
    .Replace(#9, '\t').Replace(#0, '\0');
end;

begin
  var Env := TDotEnv.Parse(#$FEFF' '#9#13#10'  # comment'#10 +
    ' export '#9'Name '#9'=  first    # old'#10 +
    'HASH=a#b'#10'HASH_START=#x'#10'COMMENT= # tail'#10'EMPTY=   '#10'export=1'#10 +
    'SINGLE=''a\n'#13#10'b'' # tail'#10 +
    'DOUBLE="a\n\r\t\"\\\$'#13#10'b"# tail'#10 +
    'BARE=a"b'#13'c'#0#10'Name=last'#10'NAME=upper');
  WriteLn('count: ', Env.Count);
  for var Key in Env.Keys do
    WriteLn(Key, '=[', Visible(Env[Key]), ']');
  var Value := 'before';
  WriteLn(Env.ContainsKey('Name'), ' ', Env.ContainsKey('name'));
  WriteLn(Env.TryGetValue('EMPTY', Value), ' [', Value, ']');
  WriteLn(Env.TryGetValue('missing', Value), ' [', Value, '] [', Env.Values['missing'], ']');
  WriteLn('empty: ', TDotEnv.Create.Count, ' ', TDotEnv.Parse('').Count);

  ShowError(#$FEFF'1A=x');
  ShowError('export '#13#10);
  ShowError('KEY x=1');
  ShowError('KEY'#13#10);
  ShowError('a=ok'#10'b=''line 2'#13#10'line 3');
  ShowError('a="line 1'#13#10'😃"x');
  ShowError('a="x\q"');
  ShowError('a="x\'#10'"');
  ShowError('a="x\');
end.
