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

destructor TKept.Destroy;
begin
  WriteLn(Name);
  inherited;
end;

end.
