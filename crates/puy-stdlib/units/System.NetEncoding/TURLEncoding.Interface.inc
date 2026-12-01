type
  TURLEncoding = class(TNetEncoding)
  protected
    function EncodeBytes(const Input: TBytes): TBytes; override;
    function DecodeBytes(const Input: TBytes): TBytes; override;
  public
    function EncodeForm(const Input: string): string;
    function DecodeForm(const Input: string): string;
  end;
