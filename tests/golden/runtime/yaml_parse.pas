// puy-test: test-fs, clock=100
program YamlParse;

// TYaml.Parse builds the DOM of every kind of value, with an alias as a copy and the merged keys
// in place; the version says which words are booleans; errors carry the line and the column in
// UTF-16 code units; ParseAll reads every document; Load reads through the installed file system.
uses
  Puy.Testing,
  Puy.Yaml,
  System.IOUtils,
  System.SysUtils;

procedure ShowError(const Text: string);
begin
  try
    TYaml.Parse(Text);
    WriteLn('no error');
  except
    on E: EYamlParseError do
      WriteLn(E.Line, ':', E.Column, ' ', E.Message);
  end;
end;

// The tree with the kinds and the marks of the values in brackets.
procedure Dump(const V: TYamlValue; const Indent: string);
begin
  Write(V.KindName);
  case V.Kind of
    TYamlKind.ykSequence:
    begin
      if V.AsSequence.IsFlow then
        Write(' (flow)');
      WriteLn;
      for var E in V.AsSequence do
      begin
        Write(Indent, '- ');
        Dump(E, Indent + '  ');
      end;
    end;
    TYamlKind.ykMapping:
    begin
      if V.AsMapping.IsFlow then
        Write(' (flow)');
      WriteLn;
      for var P in V.AsMapping do
      begin
        Write(Indent, P.Key, ': ');
        Dump(P.Value, Indent + '  ');
      end;
    end;
    TYamlKind.ykString: WriteLn(' ', V.ToYaml);
  else
    WriteLn(' ', V.ToYaml);
  end;
end;

begin
  Dump(
    TYaml.Parse(
      'plain: a b'#10'"quoted": "1"'#10'8080: 1'#10'on: no'#10'numbers: [0x1F, -2, 1e3, .inf]'#10 +
          'null: ~'#10'nested:'#10'- {t: True}'#10'- |'#10'  x'#10'  y'#10'- - !!str 1'#10
    ),
    ''
  );

  WriteLn('-- the words of YAML 1.1');
  Dump(TYaml.Parse('[yes, Off, y, "no", 012]', TYamlVersion.yv11), '');

  WriteLn('-- aliases and merged keys');
  var Doc := TYaml.Parse(
    'base: &b {x: [1], y: 2}'#10'copy: *b'#10'merged:'#10'  <<: *b'#10'  y: 3'
  ).AsMapping;
  Doc['copy'].AsMapping['x'].AsSequence.Add(TYamlInteger.Create(9));
  Write(Doc.ToYaml);

  WriteLn('-- documents');
  WriteLn(TYaml.Parse('# nothing').KindName);
  for var D in TYaml.ParseAll('a: 1'#10'---'#10'...'#10'- 2'#10) do
    WriteLn(D.KindName);
  WriteLn(Length(TYaml.ParseAll('')));

  WriteLn('-- errors');
  ShowError('a: 1'#10'---'#10'b: 2');
  ShowError('あ😀: "x" y');
  ShowError('a: 1'#13'b: 2'#13#10'c: *d');
  ShowError('a:'#10#9'b: 1');
  ShowError('? [a, b]'#10': 1');
  ShowError('- !Ref x');
  ShowError('a: {b: 1');
  ShowError(StringOfChar('[', 513));
  var Text := '- &a0 [x, x, x, x, x, x, x, x, x, x]'#10;
  for var I := 1 to 30 do
  begin
    var A := '*a' + IntToStr(I - 1);
    Text := Text + '- &a' + IntToStr(I) + ' [' + string.Join(', ', [A, A, A, A, A, A, A, A, A, A]) +
        ']'#10;
  end;
  ShowError(Text);

  WriteLn('-- files');
  TFile.WriteAllText('a.yaml', 'k: yes'#10'---'#10'2');
  WriteLn(
    Length(TYaml.LoadAll('a.yaml')),
    ' ',
    TYaml.LoadAll('a.yaml', TYamlVersion.yv11)[0].ToString
  );
  TFile.WriteAllText('b.yaml', 'k: v');
  WriteLn(TYaml.Load('b.yaml').AsMapping['k'].AsString);
  try
    TYaml.Load('missing.yaml');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end.
