.PHONY: pdf bundle clean

MAIN := main
PDF := tipiti-preprint-v1.11.0-rev3.pdf
BUNDLE := tipiti-preprint-v1.11.0-rev3-source.tar.gz
TECTONIC ?= $(shell command -v tectonic 2>/dev/null || echo $(HOME)/.local/bin/tectonic)

pdf:
	$(TECTONIC) -X compile $(MAIN).tex
	mv -f $(MAIN).pdf $(PDF)
	@ls -lh $(PDF)

bundle: pdf
	tar -czf $(BUNDLE) $(MAIN).tex references.bib
	@ls -lh $(BUNDLE)

clean:
	rm -f $(MAIN).aux $(MAIN).log $(MAIN).out $(MAIN).bbl $(MAIN).blg $(MAIN).toc $(MAIN).fls $(MAIN).fdb_latexmk $(MAIN).xdv $(MAIN).pdf
