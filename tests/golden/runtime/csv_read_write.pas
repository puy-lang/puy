program CsvReadWrite;

// TCsvReader and TCsvWriter (docs/spec/stdlib/Puy.Csv/README.md 1, 2, 3): the example of
// RFC 4180, delimiters, line breaks and quotes inside quoted fields, LF and CR LF, empty
// fields and blank lines, the header, the quoting of the writer, and round trips.

uses
  System.SysUtils, System.Classes, Puy.Csv;

// A field with its line breaks made visible
function Shown(const S: string): string;
begin
  Result := S.Replace(#13, '\r').Replace(#10, '\n');
end;

procedure ShowRows(const Rows: TArray<TArray<string>>);
begin
  for var Row in Rows do
  begin
    Write('  ', Length(Row), ':');
    for var F in Row do
      Write(' [', Shown(F), ']');
    WriteLn;
  end;
end;

procedure ShowText(const S: string);
begin
  WriteLn('  ', Shown(S));
end;

begin
  WriteLn('RFC 4180:');
  ShowRows(TCsv.ReadTable('aaa,bbb,ccc'#13#10'zzz,yyy,xxx'#13#10));
  ShowRows(TCsv.ReadTable('"aaa","b'#13#10'bb","ccc"'#13#10'zzz,yyy,xxx'));
  ShowRows(TCsv.ReadTable('"aaa","b""bb","ccc"'));

  WriteLn('LF, CR LF, empty fields, blank lines:');
  ShowRows(TCsv.ReadTable('a,b'#10'c,d'#13#10#10#13#10'e,'#10',f'#10','));
  ShowRows(TCsv.ReadTable('"a,b",""'#10'x"y, z '#10'"q'#10'r"'));
  // A CR that is not before LF is a character of the field
  ShowRows(TCsv.ReadTable('a'#13'b,c'));
  WriteLn('  empty text: ', Length(TCsv.ReadTable('')));

  WriteLn('header:');
  var R := TCsvReader.Create('name,age'#13#10'ann,30'#10'"bob, jr",4');
  WriteLn('  headers: ', string.Join('|', R.Headers));
  var Fields: TArray<string>;
  while R.ReadRow(Fields) do
    WriteLn('  line ', R.Line, ': ', R.Field['name'], ' is ', R.Field['age']);
  WriteLn('  line after the end: ', R.Line);

  WriteLn('no header:');
  var Options := TCsvOptions.Default;
  Options.HasHeader := False;
  R := TCsvReader.Create('name,age'#10'ann,30', Options);
  WriteLn('  headers: ', Length(R.Headers));
  while R.ReadRow(Fields) do
    WriteLn('  ', string.Join('|', Fields));

  WriteLn('another dialect:');
  Options := TCsvOptions.Default;
  Options.Delimiter := ';';
  Options.Quote := '''';
  ShowRows(TCsv.ReadTable('a;''b;c'';''it''''s'''#10'1,5;2', Options));

  WriteLn('writer:');
  var W := TCsvWriter.Create;
  W.WriteRow(['plain', 'a,b', 'say "hi"', 'two'#10'lines', ' lead', 'trail'#9, '']);
  W.WriteRow(['']);
  W.WriteRow([]);
  W.WriteRow(['x', 'cr'#13]);
  ShowText(W.ToString);
  Options := TCsvOptions.Default;
  Options.LineBreak := TCsvLineBreak.clLf;
  Options.Delimiter := #9;
  W := TCsvWriter.Create(Options);
  W.WriteRow(['a b', 'c'#9'd']);
  ShowText(W.ToString);

  WriteLn('round trip:');
  var Rows: TArray<TArray<string>> := [['id', 'text'], ['1', 'a "quote", and'#13#10'a line'],
    ['2', ''], ['3', ' spaced ']];
  var Text := TCsv.WriteTable(Rows);
  ShowText(Text);
  ShowRows(TCsv.ReadTable(Text));

  WriteLn('streams:');
  var Out := TBytesStream.Create;
  W := TCsvWriter.Create(Out);
  W.WriteRow(['é', 'x,y']);
  WriteLn('  ToString of a stream writer: [', W.ToString, ']');
  ShowText(TEncoding.UTF8.GetString(Copy(Out.Bytes, 0, Out.Size)));
  // A byte order mark of UTF-8 is skipped
  var Input := TBytesStream.Create([$EF, $BB, $BF, Ord('a'), Ord(','), Ord('b'), 10,
    Ord('1'), Ord(','), Ord('2')]);
  ShowRows(TCsv.ReadTableStream(Input));
  // Fields across the end of the buffer of 4096 characters: a quoted field ends at 4095 with
  // its CR LF across the end, and the doubled quote of a later field is across the next end
  var Long := StringOfChar('x', 4093);
  Input := TBytesStream.Create(TEncoding.UTF8.GetBytes('"' + Long + '"'#13#10 +
    StringOfChar('y', 4091) + ',"a""b"'#13#10'z'));
  for var Row in TCsv.ReadTableStream(Input) do
  begin
    Write('  ', Length(Row), ':');
    for var F in Row do
      Write(' ', Length(F), '/', Copy(F, Length(F) - 2, 3));
    WriteLn;
  end;
  Input := TBytesStream.Create(TEncoding.UTF8.GetBytes('k,v'#10'1,"é"'));
  R := TCsvReader.Create(Input);
  while R.ReadRow(Fields) do
    WriteLn('  ', R.Field['k'], '=', R.Field['v']);
end.
