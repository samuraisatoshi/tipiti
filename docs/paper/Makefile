.PHONY: pdf bundle clean

MAIN := main
VERSION := 1.17.0
ZENODO_DIR := zenodo/v$(VERSION)
PDF := $(ZENODO_DIR)/tipiti-preprint-v$(VERSION).pdf
BUNDLE := $(ZENODO_DIR)/tipiti-preprint-v$(VERSION)-source.tar.gz
TECTONIC ?= $(shell command -v tectonic 2>/dev/null || echo $(HOME)/.local/bin/tectonic)

pdf:
	@mkdir -p $(ZENODO_DIR)
	$(TECTONIC) -X compile $(MAIN).tex
	mv -f $(MAIN).pdf $(PDF)
	@ls -lh $(PDF)

bundle: pdf
	tar -czf $(BUNDLE) $(MAIN).tex references.bib
	@ls -lh $(BUNDLE)

clean:
	rm -f $(MAIN).aux $(MAIN).log $(MAIN).out $(MAIN).bbl $(MAIN).blg $(MAIN).toc $(MAIN).fls $(MAIN).fdb_latexmk $(MAIN).xdv $(MAIN).pdf
