program JsonWriterKeys;

// Keys are written the same however often they repeat: keys that share a slot of the writer's
// table of recent keys, EscapeNonAscii changed between keys, an empty key, and the same output
// to a string, a stream and a text writer.
uses System.Classes, System.SysUtils, System.JSON.Writers;

procedure WriteDoc(const W: TJsonTextWriter);
begin
  // 'ab', 'aZ' and 'a?' have the same length and first character
  var Keys: TArray<string> := ['ab', 'aZ', 'a?', 'ab', '', 'é', 'ab'];
  W.WriteStartArray;
  for var Round := 1 to 3 do
  begin
    W.EscapeNonAscii := Round = 2;
    W.WriteStartObject;
    for var Key in Keys do
    begin
      W.WritePropertyName(Key);
      W.WriteValue(Round);
    end;
    W.WritePropertyName('nested');
    W.WriteStartObject;
    W.WritePropertyName('ab');
    W.WriteValue('é');
    W.WriteEndObject;
    W.WriteEndObject;
  end;
  W.WriteEndArray;
end;

begin
  var W := TJsonTextWriter.Create;
  WriteDoc(W);
  var Text := W.ToString;
  WriteLn(Text);

  var Stream := TBytesStream.Create;
  WriteDoc(TJsonTextWriter.Create(Stream));
  WriteLn('stream: ', TEncoding.UTF8.GetString(Copy(Stream.Bytes, 0, Stream.Size)) = Text);
  var Target := TBytesStream.Create;
  var Writer := TStreamWriter.Create(Target);
  WriteDoc(TJsonTextWriter.Create(Writer));
  Writer.Flush;
  WriteLn('text writer: ', TEncoding.UTF8.GetString(Copy(Target.Bytes, 0, Target.Size)) = Text);

  W := TJsonTextWriter.Create;
  W.Formatting := TJsonFormatting.Indented;
  W.Indentation := 2;
  WriteDoc(W);
  WriteLn(W.ToString);
end.
