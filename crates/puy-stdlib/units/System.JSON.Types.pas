unit System.JSON.Types;

interface

uses
  System.SysUtils;

type
  TJsonToken = (
    None,
    StartObject,
    StartArray,
    PropertyName,
    &Integer,
    Float,
    &String,
    &Boolean,
    Null,
    EndObject,
    EndArray
  );

{$I System.JSON.Types/JsonTypes.Interface.inc}

implementation

{$I System.JSON.Types/JsonTypes.Implementation.inc}

end.
