Feature: The person and their device

  # WebKit takes the time zone and the language only before a page has its
  # process, so they come with the context.
  @use(timezoneId=America/New_York)
  Scenario: Time zone of the context
    Given I am on "/emulation.html"
    Then the element "#timezone" should have the text "America/New_York"

  @use(locale=de-DE)
  Scenario: Language of the context
    Given I am on "/emulation.html"
    Then the element "#language" should contain "de"

  Scenario: Dark colors
    Given I prefer a dark color scheme
    And I am on "/emulation.html"
    Then the element "#color-scheme" should have the text "dark"

  Scenario: Less motion
    Given I prefer reduced motion
    And I am on "/emulation.html"
    Then the element "#reduced-motion" should have the text "reduce"

  Scenario: The window has a size
    Given I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "1280"
    And the element "#viewport-height" should have the text "720"

  Scenario: The window gets another size
    Given the window is 800x600
    And I am on "/emulation.html"
    Then the element "#viewport-width" should have the text "800"
    And the element "#viewport-height" should have the text "600"

  Scenario: Where I am
    Given I am at 52.37, 4.89
    And I am on "/geolocation.html"
    Then I should see "52.37,4.89"
