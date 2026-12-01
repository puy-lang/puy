type
  THTMLEncoding = class(TNetEncoding)
  protected
    function EncodeBytes(const Input: TBytes): TBytes; override;
    function DecodeBytes(const Input: TBytes): TBytes; override;
  end;
