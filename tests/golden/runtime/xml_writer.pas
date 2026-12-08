program XmlWriter;

// Escape each context, preserve mixed content while indenting, and write UTF-8 without a BOM.
uses Puy.Xml, Xml.XMLIntf, System.Classes, System.SysUtils;

begin
  var W := TXmlWriter.Create(True);
  W.WriteDeclaration('1.0', 'no');
  W.WriteProcessingInstruction('go', 'now');
  W.WriteStartElement('root');
  W.WriteAttribute('a', '"&<'#9#10#13);
  W.WriteComment('kept');
  W.WriteStartElement('p:pretty', 'urn:p');
  W.WriteStartElement('leaf');
  W.WriteEndElement;
  W.WriteEndElement;
  W.WriteStartElement('mixed');
  W.WriteStartElement('before');
  W.WriteEndElement;
  W.WriteText('hé🙂 & <> '#13);
  W.WriteCData('a]]>b');
  W.WriteEndElement;
  W.WriteStartElement('paired');
  W.WriteText('');
  W.WriteEndElement;
  W.WriteEndElement;
  var ResultText := W.Finish;
  WriteLn(ResultText);
  var S := TMemoryStream.Create;
  W.SaveToStream(S);
  S.Position := 0;
  var Lead: Byte := 0;
  S.ReadData(Lead);
  WriteLn('lead byte: ', Lead);
  S.Position := 0;
  WriteLn('UTF-8: ', TStreamReader.Create(S).ReadToEnd = ResultText);
  try
    W.WriteComment('bad--dash');
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
end.
