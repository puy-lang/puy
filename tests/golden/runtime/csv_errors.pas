program CsvErrors;

// ECsvParseError (docs/spec/stdlib/Puy.Csv/README.md 1.3): a quoted field not closed, a
// character after a closing quote, the limits of the fields of a row and of the length of a
// field, a row whose number of fields is not the header's where the header is used, and the
// options the reader and the writer refuse.

uses
  System.SysUtils, Puy.Csv;

procedure Parse(const What, Text: string; const Options: TCsvOptions);
begin
  Write(What, ': ');
  try
    var Rows := TCsv.ReadTable(Text, Options);
    WriteLn(Length(Rows), ' rows');
  except
    on E: ECsvParseError do
      WriteLn(E.ClassName, ' (', E.Line, ', ', E.Column, '): ', E.Message);
  end;
end;

begin
  var Options := TCsvOptions.Default;
  Parse('unterminated', 'a,b'#10'c,"d'#10'e', Options);
  Parse('after the closing quote', 'a,"b"c', Options);
  Parse('CR after the closing quote', 'a,"b"'#13'c', Options);
  Parse('quoted then CR LF', 'a,"b"'#13#10'c', Options);
  Options.MaxFields := 3;
  Parse('three fields', 'a,b,c', Options);
  Parse('four fields', 'a,b,c'#10'a,b,c,d', Options);
  Options := TCsvOptions.Default;
  Options.MaxFieldLength := 4;
  Parse('four characters', 'abcd,"ab""c"', Options);
  Parse('five characters', 'ab,"abc""d"', Options);
  Parse('five unquoted', 'abcde', Options);

  // The header is used by Field: a row with another number of fields is an error there
  var R := TCsvReader.Create('a,b'#10'1,2,3'#10'4');
  var Fields: TArray<string>;
  while R.ReadRow(Fields) do
    try
      WriteLn(Length(Fields), ' fields: ', R.Field['a']);
    except
      on E: ECsvParseError do
        WriteLn(Length(Fields), ' fields: ', E.Message);
    end;
  try
    R := TCsvReader.Create('a'#10'1');
    R.ReadRow(Fields);
    WriteLn(R.Field['b']);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    R := TCsvReader.Create('a'#10'1');
    WriteLn(R.Field['a']);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  Options := TCsvOptions.Default;
  Options.Quote := ',';
  try
    TCsvReader.Create('', Options);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TCsvWriter.Create(System.Default(TCsvOptions));
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
