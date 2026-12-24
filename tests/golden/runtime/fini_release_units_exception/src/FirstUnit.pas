unit FirstUnit;

interface

type
  TKept = class(TRefObject)
    Name: string;
    destructor Destroy; override;
  end;

var
  First: TKept;

implementation

uses System.SysUtils;

destructor TKept.Destroy;
begin
  WriteLn(Name);
  if Name = 'second' then
    raise Exception.Create('second failed');
  inherited;
end;

end.
