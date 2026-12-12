unit Xml.XMLDoc;

interface

uses
  Puy.Xml,
  System.Classes,
  Xml.XMLIntf;

type
  EXMLDocError = Xml.XMLIntf.EXMLDocError;

{$I Xml.XMLDoc/TXMLDocument.Interface.inc}

function LoadXMLDocument(const FileName: DOMString): IXMLDocument;
function LoadXMLData(const XMLData: DOMString): IXMLDocument;
function NewXMLDocument: IXMLDocument;

implementation

uses
  System.SysUtils;

type
  // Language attributes keep their short spelling in the unit's main source.
  TXmlOwnerLinks = record
    [weak]
    Parent: IXMLNode;
    [weak]
    Owner: IXMLDocument;
  end;

  TXmlListLink = record
    [weak]
    List: IXMLNodeList;
  end;

{$I Xml.XMLDoc/XmlDom.Implementation.inc}
{$I Xml.XMLDoc/TXMLNodeList.Implementation.inc}
{$I Xml.XMLDoc/TXMLNode.Implementation.inc}
{$I Xml.XMLDoc/TXMLDocument.Implementation.inc}

end.
