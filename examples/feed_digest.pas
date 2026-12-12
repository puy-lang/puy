program FeedDigest;

uses
  Puy.Xml,
  System.Generics.Collections,
  System.Generics.Defaults,
  System.JSON,
  System.Math,
  System.SysUtils,
  Xml.XMLDoc,
  Xml.XMLIntf;

// Read a news feed in XML and build a newest-first digest of it as JSON.

type
  TEntry = record
    Id: string;
    Title: string;
    Author: string;
    Published: TDateTime;
    Tags: TArray<string>;
    Summary: string;
  end;

const
  Feed =
      '<?xml version="1.0" encoding="UTF-8"?>'#10 +
      '<feed title="Puy Weekly" lang="en">'#10 +
      '  <entry id="e-101" published="2025-11-28T09:00:00">'#10 +
      '    <title>Reading CSV &amp; TOML</title>'#10 +
      '    <author><name>Mika</name><email>mika@example.com</email></author>'#10 +
      '    <tags><tag>data</tag><tag>tutorial</tag></tags>'#10 +
      '    <summary>Typed records from text files.</summary>'#10 +
      '  </entry>'#10 +
      '  <entry id="e-103" published="2025-12-02T17:45:00">'#10 +
      '    <title>Caf&#233; menus with &#x2615; icons</title>'#10 +
      '    <author><name>Jonas</name></author>'#10 +
      '    <tags><tag>unicode</tag></tags>'#10 +
      '    <summary><![CDATA[Use <b>bold</b> & "quotes" freely here.]]></summary>'#10 +
      '  </entry>'#10 +
      '  <entry id="e-102" published="2025-11-30T12:30:00">'#10 +
      '    <title>Ten small HTTP services</title>'#10 +
      '    <author><name>Mika</name></author>'#10 +
      '    <tags><tag>http</tag><tag>services</tag><tag>tutorial</tag></tags>'#10 +
      '    <summary>From a single handler to routing and middleware.</summary>'#10 +
      '  </entry>'#10 +
      '</feed>'#10;

function ReadEntry(const Node: IXMLNode): TEntry;
begin
  Result := Default(TEntry);
  Result.Id := Node.Attributes['id'].AsString;
  Result.Published := TXmlConvert.AsType<TDateTime>(Node.Attributes['published']);
  Result.Title := Node.ChildNodes['title'].Text;
  Result.Author := Node.ChildNodes['author'].ChildNodes['name'].Text;
  var Tags := Node.ChildNodes['tags'].ChildNodes;
  for var I := 0 to Tags.Count - 1 do
    Result.Tags := Result.Tags + [Tags[I].Text];
  Result.Summary := Node.ChildNodes['summary'].Text;
end;

function BuildDigest(const FeedTitle: string; const Entries: TArray<TEntry>): TJSONObject;
begin
  Result := TJSONObject.Create;
  Result.AddPair('feed', FeedTitle);
  Result.AddPair('count', Int64(Length(Entries)));
  var Items := TJSONArray.Create;
  for var Entry in Entries do
  begin
    var Item := TJSONObject.Create;
    Item.AddPair('id', Entry.Id);
    Item.AddPair('title', Entry.Title);
    Item.AddPair('author', Entry.Author);
    Item.AddPair('published', Entry.Published.ToString);
    var Tags := TJSONArray.Create;
    for var Tag in Entry.Tags do
      Tags.Add(Tag);
    Item.AddPair('tags', Tags);
    Item.AddPair('summary', Entry.Summary);
    Items.Add(Item);
  end;
  Result.AddPair('entries', Items);
end;

begin
  var Doc := LoadXMLData(Feed);
  var Root := Doc.DocumentElement;
  var Entries: TArray<TEntry> := [];
  for var I := 0 to Root.ChildNodes.Count - 1 do
    if Root.ChildNodes[I].NodeName = 'entry' then
      Entries := Entries + [ReadEntry(Root.ChildNodes[I])];

  TArray.Sort<TEntry>(
    Entries,
    TComparer<TEntry>.Construct(
      function(const A, B: TEntry): Integer
      begin
        Result := CompareValue(B.Published, A.Published);
      end
    )
  );

  var Digest := BuildDigest(Root.Attributes['title'].AsString, Entries);
  WriteLn(Digest.Format(2));
  WriteLn('Newest: ', Digest.GetValue<string>('entries[0].title'));
end.
