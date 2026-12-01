program JsonWriter;

// The writer validates call order before emitting output and preserves numbers and Unicode.
uses System.Classes, System.SysUtils, System.JSON.Types, System.JSON.Writers;

type
  TShortStream = class(TMemoryStream)
  public
    BlockWrites: Boolean;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TShortStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if BlockWrites then
    Exit(0);
  if Count > 7 then
    Count := 7;
  Result := inherited Write(Buffer, Offset, Count);
end;

procedure Layout(Width: Integer; Formatting: TJsonFormatting);
begin
  var W := TJsonTextWriter.Create;
  W.Formatting := Formatting;
  if Width >= 0 then
    W.Indentation := Width;
  W.WriteStartObject;
  W.WritePropertyName('name');
  W.WriteValue('a');
  W.WritePropertyName('tags');
  W.WriteStartArray;
  W.WriteValue(True);
  W.WriteNull;
  W.WriteValue(False);
  W.WriteEndArray;
  W.WritePropertyName('empty object');
  W.WriteStartObject;
  W.WriteEndObject;
  W.WritePropertyName('empty array');
  W.WriteStartArray;
  W.WriteEndArray;
  W.WriteEndObject;
  WriteLn(W.ToString);
end;

procedure Values;
begin
  var W := TJsonTextWriter.Create;
  W.WriteStartArray;
  W.WriteValue(Int64(-9223372036854775808));
  W.WriteValue(UInt64(18446744073709551615));
  W.WriteValue(Double(0.1) + Double(0.2));
  W.WriteValue(Double(0.0001));
  W.WriteValue(Double(1e20));
  W.WriteValue(Double(1.5e-7));
  W.WriteValue(StrToFloat('-0'));
  W.WriteValue(Single(0.1));
  W.WriteValue(Currency(1.5));
  W.WriteValue(Currency(2));
  W.WriteValue(Currency(-0.0001));
  var Minimum: Currency := -922337203685477;
  Minimum := Minimum - Currency(0.5808);
  W.WriteValue(Minimum);
  W.WriteNumber('1E+400');
  W.WriteNumber('-0');
  W.WriteNumber('0.10');

  var S := '"\/'#8#9#10#12#13#0#31#127'é'#$2028'😀'#$D800'x'#$DC00;
  W.WriteValue(S);
  W.EscapeNonAscii := True;
  W.WriteValue(S);
  W.WriteEndArray;
  var Visible := StringReplace(W.ToString, #127, '<DEL>', [TReplaceFlag.rfReplaceAll]);
  WriteLn(StringReplace(Visible, #$2028, '<LS>', [TReplaceFlag.rfReplaceAll]));
end;

procedure InvalidCalls;
begin
  var W := TJsonTextWriter.Create;
  try
    W.WriteEndArray;
  except
    on E: EJSONException do WriteLn(E.ClassName, ': ', E.Message, ' [', W.ToString, ']');
  end;
  try
    W.WritePropertyName('outside');
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;

  W.WriteStartObject;
  try
    W.WriteNull;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  W.WritePropertyName('array');
  try
    W.WritePropertyName('again');
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  try
    W.WriteEndObject;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  W.WriteStartArray;
  try
    W.WriteEndObject;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  W.MaxDepth := 2;
  try
    W.WriteStartArray;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, '] depth=', W.Depth);
  end;

  var InvalidNumbers: TArray<string> := ['x', '', ' 1', '1 ', '1e', '1.', '01', '+1', '0x1', '1+2'];
  for var Text in InvalidNumbers do
    try
      W.WriteNumber(Text);
    except
      on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
    end;
  try
    W.WriteValue(StrToFloat('NaN'));
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  try
    W.WriteValue(Single(StrToFloat('INF')));
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  try
    W.WriteValue(StrToFloat('-INF'));
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
  W.WriteValue(Int64(42));
  W.WriteEndArray;
  W.WriteEndObject;
  try
    W.WriteStartArray;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, '] depth=', W.Depth);
  end;
  try
    W.WriteNull;
  except
    on E: EJSONException do WriteLn(E.Message, ' [', W.ToString, ']');
  end;
end;

procedure Settings;
begin
  var W := TJsonTextWriter.Create;
  WriteLn(W.Indentation, ' ', W.MaxDepth, ' ', W.Formatting = TJsonFormatting.None,
    ' ', W.EscapeNonAscii, ' ', W.Depth);
  W.Formatting := TJsonFormatting.Indented;
  W.Indentation := 100;
  W.WriteStartArray;
  W.WriteValue('a');
  W.Formatting := TJsonFormatting.None;
  W.EscapeNonAscii := True;
  W.WriteValue('é');
  W.WriteEndArray;
  WriteLn(W.ToString);

  W := TJsonTextWriter.Create;
  W.MaxDepth := 0;
  for var I := 1 to 512 do
    W.WriteStartArray;
  try
    W.WriteStartArray;
  except
    on E: EJSONException do WriteLn(E.Message, ' ', W.Depth, ' ', Length(W.ToString));
  end;
  for var I := 1 to 512 do
    W.WriteEndArray;
  WriteLn(W.Depth, ' ', Length(W.ToString));
end;

procedure Output;
begin
  var M: TMemoryStream := TShortStream.Create;
  M.WriteText('x');
  var W := TJsonTextWriter.Create(M);
  W.WriteStartArray;
  WriteLn('before flush: ', M.Size, ' ', W.ToString);
  W.Flush;
  WriteLn('after flush: ', M.Size);
  var LongText := StringOfChar('a', 4093) + '😀é';
  W.WriteValue(LongText);
  W.WriteEndArray;
  W := nil;
  WriteLn('stream: ', M.Size, ' ',
    TEncoding.Default.GetString(M.ToBytes) = 'x["' + LongText + '"]');

  M := TMemoryStream.Create;
  var T := TStreamWriter.Create(M, nil, 8192);
  T.AutoFlush := False;
  W := TJsonTextWriter.Create(T);
  W.WriteStartArray;
  W.WriteValue('pending');
  WriteLn('before drop: ', M.Size);
  W := nil;
  T.Write(']');
  T.Flush;
  WriteLn('text writer: ', TEncoding.Default.GetString(M.ToBytes));

  W := TJsonTextWriter.Create(T);
  W.WriteNull;
  WriteLn('top-level flush: ', TEncoding.Default.GetString(M.ToBytes));
  try
    var Missing: TTextWriter := nil;
    TJsonTextWriter.Create(Missing);
  except
    on E: EArgumentException do WriteLn(E.Message);
  end;
  try
    var Missing: TStream := nil;
    TJsonTextWriter.Create(Missing);
  except
    on E: EArgumentException do WriteLn(E.Message);
  end;
end;

procedure UnwindWithBufferedOutput(const M: TShortStream);
begin
  var W := TJsonTextWriter.Create(M);
  W.WriteStartArray;
  M.BlockWrites := True;
  raise EArgumentException.Create('original failure');
end;

procedure FlushFailure;
begin
  var M := TShortStream.Create;
  try
    UnwindWithBufferedOutput(M);
  except
    on E: EWriteError do
      WriteLn(E.ClassName, ': ', E.Message, '; suppressed: ', E.Suppressed[0].Message);
  end;
  M.BlockWrites := False;
  M.WriteText('open');
  WriteLn(TEncoding.Default.GetString(M.ToBytes));
end;

begin
  Layout(-1, TJsonFormatting.None);
  Layout(-1, TJsonFormatting.Indented);
  Layout(2, TJsonFormatting.Indented);
  Layout(0, TJsonFormatting.Indented);
  Values;
  InvalidCalls;
  Settings;
  Output;
  FlushFailure;
end.
