program RecordsInterfaces;
type
  TPoint = record
    X, Y: Integer;
    function Length: Double;
    class function Origin: TPoint; static;
  end;
  TEmpty = record
  end;
  IShape = interface
    ['{6B29FC40-CA47-1067-B31D-00DD010662DA}']
    function Area: Double;
    property Name: string read GetName;
  end;
  ICircle = interface(IShape)
    function Radius: Double;
  end;
  ISource<T> = interface(IGetter<T>)
    function Next: ISource<T>;
  end;
  IForward = interface;
  TStringHelper = record helper for string
    function Shout: string;
  end;
var
  Origin: record
    X, Y: Integer;
  end;
begin
end.
