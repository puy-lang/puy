unit System.JSON;

interface

uses
  System.Classes,
  System.Generics.Collections,
  System.JSON.Readers,
  System.JSON.Types,
  System.JSON.Writers,
  System.SysUtils;

type
  EJSONException = System.JSON.Types.EJSONException;
  EJSONParseException = System.JSON.Types.EJSONParseException;
  TJSONParseOptions = System.JSON.Types.TJSONParseOptions;
  TJSONDuplicateKeys = System.JSON.Types.TJSONDuplicateKeys;

{$I System.JSON/TJSONValue.Interface.inc}
{$I System.JSON/TJSONString.Interface.inc}
{$I System.JSON/TJSONNumber.Interface.inc}
{$I System.JSON/TJSONBool.Interface.inc}
{$I System.JSON/TJSONNull.Interface.inc}
{$I System.JSON/TJSONPair.Interface.inc}
{$I System.JSON/TJSONObject.Interface.inc}
{$I System.JSON/TJSONArray.Interface.inc}

implementation

uses
  System.JSON.Internal,
  System.Math,
  System.Rtti;

{$I System.JSON/TJSONString.Implementation.inc}
{$I System.JSON/TJSONNumber.Implementation.inc}
{$I System.JSON/TJSONBool.Implementation.inc}
{$I System.JSON/TJSONNull.Implementation.inc}
{$I System.JSON/TJSONPair.Implementation.inc}
{$I System.JSON/TJSONObject.Implementation.inc}
{$I System.JSON/TJSONArray.Implementation.inc}
{$I System.JSON/JsonTree.Implementation.inc}
{$I System.JSON/TJSONValue.Implementation.inc}

end.
