unit Demo.App;

interface

function Title: string;

implementation

resourcestring
  STitle = 'Demo';

function Title: string;
begin
  Result := STitle;
end;

end.
