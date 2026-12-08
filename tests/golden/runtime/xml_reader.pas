program XmlReader;

// Pull tokens from a string and short-read UTF-16 streams, including internal entities.
uses Puy.Xml, System.Classes, System.SysUtils;

type
  TShortStream = class(TBytesStream)
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TShortStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count > 1 then
    Count := 1;
  Result := inherited Read(Buffer, Offset, Count);
end;

procedure PrintTokens(R: TXmlReader);
begin
  while R.Read do
  begin
    WriteLn(R.NodeType, ' ', R.Depth, ' ', R.Name, ' [', R.NamespaceURI, '] [', R.Value,
      '] ', R.IsEmptyElement, ' @', R.Line, ':', R.Column);
    for var I := 0 to R.AttributeCount - 1 do
    begin
      var A := R.GetAttribute(I);
      WriteLn('  ', A.Name, ' ', A.Prefix, ' ', A.LocalName, ' [', A.NamespaceURI,
        '] [', R.GetAttribute(A.Name), ']');
    end;
  end;
  WriteLn('end: ', R.NodeType, ' ', R.Read);
end;

begin
  var Source := '<!DOCTYPE p:r SYSTEM "example.dtd" [' +
    '<!ENTITY hello "hi&#33;"><!ENTITY item "<p:item/>"><!ATTLIST p:r extra CDATA "absent">]>' +
    #13#10'<?go now?><p:r id="&hello;" xmlns:p="urn:p">'#13'&item;A&#x1F600;&amp;' +
    '<![CDATA[<>]]><!--ok--></p:r>';
  PrintTokens(TXmlReader.Create(Source));
  var Text := '<?xml version="1.0" encoding="UTF-16"?><a>é😀</a>';
  var Bytes := TEncoding.Unicode.GetPreamble + TEncoding.Unicode.GetBytes(Text);
  var Stream := TShortStream.Create(Bytes);
  var R := TXmlReader.Create(Stream);
  PrintTokens(R);
  R := nil;
  WriteLn('stream open: ', Stream.Position = Stream.Size);
  Text := '<?xml version="1.0" encoding="UTF-16BE"?><a>日</a>';
  PrintTokens(TXmlReader.Create(TShortStream.Create(TEncoding.BigEndianUnicode.GetBytes(Text))));

  // The first token is available before the trailing content is read.
  var LongStream := TShortStream.Create(TEncoding.Default.GetBytes('<a>' +
    StringOfChar(' ', 5000) + '</a>'));
  R := TXmlReader.Create(LongStream);
  WriteLn('pull: ', R.Read, ' ', LongStream.Position < LongStream.Size);
end.
