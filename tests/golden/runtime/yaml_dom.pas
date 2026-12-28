program YamlDom;

// A DOM built in code is written as YAML: blocks indented by two spaces, brackets for the values
// marked IsFlow and the empty ones, strings plain, literal (|) or in double quotes. What YAML 1.1
// or 1.2 would read as another type is quoted. The written text parses back to the same text,
// with the words of both versions.
uses
  Puy.Yaml,
  System.Math,
  System.SysUtils;

procedure Check(const V: TYamlValue);
begin
  var Text := V.ToYaml;
  Write(Text);
  if (TYaml.Parse(Text).ToYaml = Text) and
      (TYaml.Parse(Text, TYamlVersion.yv11).ToYaml = Text) then
    WriteLn('(parses back)')
  else
    WriteLn('(DIFFERENT)');
end;

procedure Refused(const Proc: TProc);
begin
  try
    Proc();
    WriteLn('no error');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Doc := TYamlMapping.Create;
  Doc['name'] := TYamlString.Create('web');
  Doc['replicas'] := TYamlInteger.Create(3);
  Doc['ready'] := TYamlBoolean.Create(True);
  Doc['owner'] := TYamlNull.Create;
  var Floats := TYamlSequence.Create;
  Floats.IsFlow := True;
  var Numbers: TArray<Double> := [1, 0.1, -0.0, 1e300, 1.5e-7, NaN, Infinity, -Infinity];
  for var F in Numbers do
    Floats.Add(TYamlFloat.Create(F));
  Doc['floats'] := Floats;
  Doc['none'] := TYamlSequence.Create;
  Doc['empty'] := TYamlMapping.Create;
  var Steps := TYamlSequence.Create;
  var Step := TYamlMapping.Create;
  Step['run'] := TYamlString.Create('make'#10'  make test'#10);
  Step['with'] := TYamlMapping.Create;
  Step['with'].AsMapping['on'] := TYamlString.Create('push');
  Step['with'].AsMapping['8080'] := TYamlString.Create('8080');
  Steps.Add(Step);
  var Inner := TYamlSequence.Create;
  Inner.Add(TYamlString.Create('a'));
  Inner.Add(TYamlString.Create('b'));
  Steps.Add(Inner);
  Doc['steps'] := Steps;
  Check(Doc);

  WriteLn('-- strings');
  var Strings := TYamlSequence.Create;
  var Words: TArray<string> := [
    'plain text',
    'a:b, c#d',
    '-x',
    'http://localhost:80/',
    'あ😀',
    '',
    ' a',
    'a ',
    '-',
    '- a',
    '---',
    '# a',
    'a: b',
    'a #b',
    'a:',
    '&a',
    '"q"',
    'a "q" \',
    'null',
    'True',
    'no',
    'Y',
    '~',
    '<<',
    '12',
    '012',
    '1:30',
    '1_000',
    '1.2.3',
    '2026-12-25',
    '0X1F',
    '0x1F',
    '.5',
    '.inf',
    'beef',
    '1st',
    'a'#9'b',
    'a'#0#27#$85#$2028
  ];
  for var S in Words do
    Strings.Add(TYamlString.Create(S));
  Check(Strings);
  // A lone surrogate has no form in YAML
  WriteLn(TYamlString.Create('a'#$D800).ToYaml);

  WriteLn('-- strings of many lines');
  var Lines := TYamlMapping.Create;
  Lines['none'] := TYamlString.Create('a'#10#10' b: c'#10'# d');
  Lines['one'] := TYamlString.Create('a'#9'b'#10);
  Lines['more'] := TYamlString.Create('a'#10#10#10);
  Lines['only'] := TYamlString.Create(#10);
  Lines['blank first'] := TYamlString.Create(' a'#10'b');
  Lines['blank last'] := TYamlString.Create('a'#10'  ');
  Lines['return'] := TYamlString.Create('a'#13#10'b');
  Lines['key'#10'of two'] := TYamlString.Create('x');
  Check(Lines);
  Check(TYamlString.Create('a'#10'b'));

  WriteLn('-- in brackets');
  var Flow := TYamlMapping.Create;
  Flow.IsFlow := True;
  Flow['a,b'] := TYamlString.Create('x]');
  Flow['really?'] := TYamlString.Create('a::b');
  Flow['c'] := TYamlString.Create('two'#10'lines');
  var Block := TYamlSequence.Create;
  Block.Add(TYamlString.Create('x'));
  Flow['d'] := Block;
  Check(Flow);
  WriteLn;
  var Long := TYamlMapping.Create;
  Long[StringOfChar('k', 1001)] := TYamlInteger.Create(1);
  Long['l'] := TYamlInteger.Create(2);
  WriteLn(
    Copy(Long.ToYaml, 1, 4),
    '...',
    Copy(Long.ToYaml, 1000, 100),
    TYaml.Parse(Long.ToYaml).AsMapping.Count
  );
  WriteLn(TYaml.WriteAll([Doc['name'], Block, TYamlNull.Create]), '[', TYaml.WriteAll([]), ']');

  // The escapes of a key count for its length
  Long.Remove(Long.Keys[0]);
  Long[StringOfChar(#$2028, 200)] := TYamlInteger.Create(1);
  WriteLn(Copy(Long.ToYaml, 1, 12));

  WriteLn('-- editing');
  Steps.Delete(0);
  Steps.Insert(0, TYamlInteger.Create(1));
  Steps[1] := TYamlInteger.Create(2);
  WriteLn(Steps.ToYaml, Steps.Count);
  Doc['name'] := TYamlString.Create('api');
  WriteLn(
    Doc.Remove('floats'),
    ' ',
    Doc.Remove('floats'),
    ' ',
    Doc.ContainsKey('owner'),
    ' ',
    Doc['owner'].IsNull,
    ' ',
    Doc['missing'] = nil,
    ' ',
    Doc.Count
  );
  for var P in Doc do
    Write(P.Key, '=', P.Value.KindName, '; ');
  WriteLn;
  var V: TYamlValue := nil;
  WriteLn(
    Doc.TryGetValue('name', V),
    ' ',
    V.AsString,
    ' ',
    Doc.Keys[1],
    ' ',
    Doc.Pairs[1].Value.AsInt64,
    ' ',
    Doc['replicas'].AsDouble:0:1,
    ' ',
    Doc['ready'].AsBoolean
  );

  WriteLn('-- errors');
  Refused(
    procedure
    begin
      Doc['name'].AsInt64
    end
  );
  Refused(
    procedure
    begin
      Doc['owner'].AsString
    end
  );
  Refused(
    procedure
    begin
      Doc['replicas'].AsMapping
    end
  );
  Refused(
    procedure
    begin
      Doc.AsSequence
    end
  );
  Refused(
    procedure
    begin
      Steps.Add(nil)
    end
  );
  Refused(
    procedure
    begin
      TYaml.WriteAll([nil])
    end
  );
  Refused(
    procedure
    begin
      Doc['x'] := nil
    end
  );
  Refused(
    procedure
    begin
      WriteLn(Steps[2].Kind = TYamlKind.ykNull)
    end
  );
  Refused(
    procedure
    begin
      WriteLn(Doc.Keys[-1])
    end
  );
end.
