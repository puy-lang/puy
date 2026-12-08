program XmlLimits;

// Report precise parse failures and prove that each limit can be enforced independently.
uses Puy.Xml, Xml.XMLIntf, System.SysUtils, System.Classes;

procedure Check(const Caption, Source: string; const Options: TXMLParseOptions);
begin
  try
    var R := TXmlReader.Create(Source, Options);
    while R.Read do
    begin
    end;
    WriteLn(Caption, ': accepted');
  except
    on E: EXMLDocError do
      WriteLn(Caption, ': ', E.ClassName, ': ', E.Message, ' @', E.Line, ':', E.Column);
  end;
end;

begin
  var Options := TXMLParseOptions.Default;
  var Prefix := '<!DOCTYPE a [<!ENTITY word "hello">]><a>';
  Check('defaults', Prefix + '&word;</a>', Options);
  Options.MaxEntityExpansions := 2;
  Check('count', Prefix + '&word;&word;&word;</a>', Options);
  Options.MaxEntityExpansions := 0;
  Options.MaxExpansionFactor := 0;
  Options.MinExpansionBudget := 0;
  Check('predefined and numeric', '<a>&amp;&#65;</a>', Options);
  Options := TXMLParseOptions.Default;
  Options.MaxExpansionFactor := 0;
  Options.MinExpansionBudget := 4;
  Check('size', Prefix + '&word;</a>', Options);
  Options.MinExpansionBudget := 5;
  Check('exact size', Prefix + '&word;</a>', Options);
  Options := TXMLParseOptions.Default;

  var Chain := '<!DOCTYPE a [<!ENTITY e0 "one">';
  for var I := 1 to 8 do
    Chain := Chain + '<!ENTITY e' + IntToStr(I) + ' "&e' + IntToStr(I - 1) + ';">';
  Check('eight entities', Chain + ']><a>&e7;</a>', Options);
  Check('nine entities', Chain + ']><a>&e8;</a>', Options);
  Check('external identifier only', '<!DOCTYPE a SYSTEM "unused.dtd"><a/>', Options);
  Check('external entity', '<!DOCTYPE a [<!ENTITY external SYSTEM "unused.txt">]><a>&external;</a>',
    Options);
  Check('parameter entity', '<!DOCTYPE a [<!ENTITY % p "text">%p;]><a/>', Options);

  var Tree := '';
  for var I := 1 to 512 do
    Tree := Tree + '<a>';
  Check('depth', Tree + '<end/>', Options);
  Options := TXMLParseOptions.Default;
  Options.MaxAttributes := 1;
  Check('attributes', '<a x="1" y="2"/>', Options);
  Options := TXMLParseOptions.Default;
  Options.MaxNameLength := 2;
  Check('name length', '<abc/>', Options);
  Options := TXMLParseOptions.Default;
  Check('attribute twice', '<a x="1" x="2"/>', Options);
  Check('expanded attribute twice', '<a xmlns:p="urn:x" xmlns:q="urn:x" p:x="1" q:x="2"/>', Options);
  Check('undeclared prefix', '<p:a/>', Options);
  Check('end tag', '<a>'#13#10'😀</b>', Options);
  Check('character', '<a>'#1'</a>', Options);
  Check('encoding', '<?xml version="1.0" encoding="ISO-8859-1"?><a/>', Options);
  try
    var R := TXmlReader.Create(TBytesStream.Create([$3C, $61, $3E, $C3, $78]));
    while R.Read do
    begin
    end;
  except
    on E: EXmlParseError do WriteLn('UTF-8: ', E.Message, ' @', E.Line, ':', E.Column);
  end;
end.
