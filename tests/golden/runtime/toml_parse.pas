// puy-test: test-fs, clock=100
program TomlParse;

// TToml.Parse builds the DOM of every kind of TOML 1.0 value; errors carry the line and the
// column in UTF-16 code units; Load reads through the installed file system.
uses System.SysUtils, System.IOUtils, Puy.Toml, Puy.Testing;

procedure ShowError(const Text: string);
begin
  try
    TToml.Parse(Text);
    WriteLn('no error');
  except
    on E: ETomlParseError do
      WriteLn(E.Line, ':', E.Column, ' ', E.Message);
  end;
end;

// The tree with the kinds and the marks of the tables and arrays.
procedure Dump(const V: TTomlValue; const Indent: string);
begin
  case V.Kind of
    TTomlKind.tkTable:
      begin
        if V.AsTable.IsInline then
          WriteLn('table (inline)')
        else
          WriteLn('table');
        for var P in V.AsTable do
        begin
          Write(Indent, '  ', P.Key, ': ');
          Dump(P.Value, Indent + '  ');
        end;
      end;
    TTomlKind.tkArray:
      begin
        WriteLn('array of ', V.AsArray.Count);
        for var E in V.AsArray do
        begin
          Write(Indent, '  - ');
          Dump(E, Indent + '  ');
        end;
      end;
  else
    WriteLn(V.KindName, ' ', V.ToToml);
  end;
end;

begin
  var Doc := TToml.Parse(#$FEFF'# A document'#13#10 +
    'title = "TOML \"Example\"\u00e9"'#10 +
    'path = ''C:\Users\nodejs'''#10 +
    'multi = """'#10'one \'#10'   two'#10'"""'#10 +
    'raw = '''''''#10'line ''one'''#10'line two'''''''#10 +
    'ints = [+99, -17, 1_000, 0xDEAD_beef, 0o755, 0b1101]'#10 +
    'floats = [3.1415, -0.01, 5e+22, 6.626e-34, inf, -inf, nan, -0.0]'#10 +
    'flags = [true, false]'#10 +
    'dates = [1979-05-27T07:32:00Z, 1979-05-27T00:32:00.999999-07:00, 1979-05-27 07:32:00, 1979-05-27, 00:32:00.5]'#10 +
    'point = { x = 1, y.z = 2 }'#10 +
    '"quoted key" = 1'#10 +
    'a.b.c = "dotted"'#10 +
    '[server]'#10 +
    'host = "localhost"'#10 +
    '[server.tls]'#10 +
    '[[products]]'#10 +
    'name = "Hammer"'#10 +
    '[products.dims]'#10 +
    'w = 1'#10 +
    '[[products]]'#10 +
    'name = "Nail"'#10);
  Write('root: ');
  Dump(Doc, '');

  WriteLn('-- values');
  WriteLn(Doc['title'].AsString);
  WriteLn(Doc['ints'].AsArray[3].AsInt64);
  WriteLn(Doc['ints'].AsArray[3].AsDouble);
  var D := Doc['dates'].AsArray[1] as TTomlDateTime;
  WriteLn(D.Year, ' ', D.Month, ' ', D.Day, ' ', D.Hour, ' ', D.Minute, ' ', D.Second, ' ',
    D.Nanosecond, ' ', D.OffsetMinutes);
  WriteLn(D.AsInstant.ToString);
  WriteLn(DateTimeToStr(Doc['dates'].AsArray[2].AsDateTime));
  WriteLn(DateTimeToStr(Doc['dates'].AsArray[3].AsDateTime));
  WriteLn(TimeToStr(Doc['dates'].AsArray[4].AsDateTime));
  WriteLn(Doc['server'].AsTable['host'].AsString, ' ', Doc.ContainsKey('missing'),
    ' ', Doc['missing'] = nil);
  var V: TTomlValue;
  WriteLn(Doc.TryGetValue('title', V), ' ', V.KindName);

  WriteLn('-- wrong kinds');
  for var Probe := 0 to 5 do
    try
      case Probe of
        0: Doc['title'].AsInt64;
        1: Doc['ints'].AsArray[0].AsString;
        2: Doc['floats'].AsArray[0].AsInt64;
        3: Doc['title'].AsTable;
        4: Doc['dates'].AsArray[0].AsDateTime;
        5: Doc['dates'].AsArray[2].AsInstant;
      end;
    except
      on E: ETomlError do
        WriteLn(E.ClassName, ': ', E.Message);
    end;

  WriteLn('-- errors');
  ShowError('a = 1'#10'a = 2');
  ShowError('[a]'#10'x = 1'#10'[a]');
  ShowError('a.b = 1'#10'[a]');
  ShowError('a = {b = 1}'#10'[a.c]');
  ShowError('a = []'#10'[[a]]');
  ShowError('a = "unterminated');
  ShowError('a = "\q"');
  ShowError('a = 0x');
  ShowError('a = 9223372036854775808');
  ShowError('a = 2023-02-29');
  ShowError('a = {b = 1,}');
  ShowError('a = [1 2]');
  ShowError('a = 1'#13'b = 2');
  // The column counts UTF-16 code units: the key has one character of two units
  ShowError('"日本😀" = ');
  var Deep := '[a';
  for var I := 1 to 600 do
    Deep := Deep + '.a';
  ShowError(Deep + ']');

  WriteLn('-- deep');
  // 511 nested arrays under the top-level table: the deepest the parser takes
  var Nested := 'a = ';
  for var I := 1 to 511 do
    Nested := Nested + '[';
  for var I := 1 to 511 do
    Nested := Nested + ']';
  var Deepest := TToml.Parse(Nested)['a'];
  var Levels := 1;
  while Deepest.AsArray.Count > 0 do
  begin
    Deepest := Deepest.AsArray[0];
    Inc(Levels);
  end;
  WriteLn(Levels, ' ', TToml.Parse(Nested).ToToml = Nested + #10);

  WriteLn('-- load');
  TFileSystem.Install(TMemoryFileSystem.Create);
  TFile.WriteAllText('app.toml', 'name = "app"'#10'[deps]'#10'x = "1.0"'#10);
  var Loaded := TToml.Load('app.toml');
  WriteLn(Loaded['name'].AsString, ' ', Loaded['deps'].AsTable['x'].AsString);
  try
    TToml.Load('missing.toml');
  except
    on E: EFileNotFoundException do
      WriteLn(E.ClassName);
  end;
end.
