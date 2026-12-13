package main

import (
	"fmt"
	p "modemode"
)

func main() {
	// 'a' pushes STR mode; in STR mode only STR_CONTENT matches (~[']+);
	// 'b' inside string-mode... wait ~['] excludes only '. Let me use 'b' content.
	lx := p.NewModeLexer("ab'c")
	toks, err := lx.Tokenize()
	fmt.Println(toks, err)
}
