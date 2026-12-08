use crate::PdfMergeError;

/// Which pages of an input to merge, in the order they're merged.
#[derive(Debug, Clone, Default)]
pub(crate) struct PageSelection {
    pub(crate) range: Option<String>,
    pub(crate) parity: Option<Parity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parity {
    Odd,
    Even,
}

impl PageSelection {
    /// The page numbers, from 1, of an input with `count` pages.
    pub(crate) fn resolve(&self, input: usize, count: u32) -> Result<Vec<u32>, PdfMergeError> {
        let mut pages = match &self.range {
            Some(range) => parse(range, input, count)?,
            None => (1..=count).collect(),
        };

        if let Some(parity) = self.parity {
            pages.retain(|page| (page % 2 == 1) == (parity == Parity::Odd));
        }

        Ok(pages)
    }
}

/// Parses a range such as `1-3,5,8-`, where `8-` runs to the last page.
fn parse(range: &str, input: usize, count: u32) -> Result<Vec<u32>, PdfMergeError> {
    let invalid = || PdfMergeError::InvalidPageRange {
        input,
        range: range.to_owned(),
    };
    let page = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .filter(|&page| page >= 1)
            .ok_or_else(invalid)
    };

    let mut pages = Vec::new();
    for part in range.split(',') {
        let (first, last) = match part.split_once('-') {
            None => page(part).map(|page| (page, page))?,
            Some((first, last)) if last.trim().is_empty() => (page(first)?, count),
            Some((first, last)) => (page(first)?, page(last)?),
        };

        if let Some(page) = [first, last].into_iter().find(|&page| page > count) {
            return Err(PdfMergeError::PageOutOfRange {
                input,
                page,
                pages: count,
            });
        }
        if first > last {
            return Err(invalid());
        }

        pages.extend(first..=last);
    }

    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(range: &str, count: u32) -> Result<Vec<u32>, PdfMergeError> {
        let selection = PageSelection {
            range: Some(range.to_owned()),
            parity: None,
        };

        selection.resolve(0, count)
    }

    #[test]
    fn without_a_range_every_page_is_merged() {
        assert_eq!(PageSelection::default().resolve(0, 3).unwrap(), [1, 2, 3]);
    }

    #[test]
    fn ranges_single_pages_and_open_ended_ranges_keep_their_order() {
        assert_eq!(pages("1-3,5,8-", 10).unwrap(), [1, 2, 3, 5, 8, 9, 10]);
        assert_eq!(pages("4", 10).unwrap(), [4]);
        assert_eq!(pages(" 9 - , 2 ", 10).unwrap(), [9, 10, 2]);
        assert_eq!(pages("2,2", 3).unwrap(), [2, 2]);
    }

    #[test]
    fn odd_and_even_keep_the_pages_with_those_numbers() {
        let odd = PageSelection {
            range: None,
            parity: Some(Parity::Odd),
        };
        let even = PageSelection {
            range: Some("2-".to_owned()),
            parity: Some(Parity::Even),
        };

        assert_eq!(odd.resolve(0, 5).unwrap(), [1, 3, 5]);
        assert_eq!(even.resolve(0, 5).unwrap(), [2, 4]);
    }

    #[test]
    fn a_page_past_the_last_is_out_of_range() {
        for (range, page) in [("11", 11), ("8-12", 12), ("11-", 11)] {
            assert!(
                matches!(
                    pages(range, 10),
                    Err(PdfMergeError::PageOutOfRange { input: 0, page: p, pages: 10 }) if p == page
                ),
                "{range}"
            );
        }
    }

    #[test]
    fn other_ranges_are_invalid() {
        for range in ["", "a", "0", "1-0", "3-1", "-3", "1--2", "1-2-3", "1,,2"] {
            assert!(
                matches!(
                    pages(range, 10),
                    Err(PdfMergeError::InvalidPageRange { input: 0, range: r }) if r == range
                ),
                "{range}"
            );
        }
    }
}
