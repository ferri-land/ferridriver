Feature: Names of elements

  Background:
    Given I am on "/locators.html"

  Scenario: By kind and name
    Then I should see the "Submit" button
    And I should see the "Main" navigation
    And I should see 3 links in the "Main" navigation
    And I should see the "About" link in the navigation

  Scenario: Fields by their label or placeholder
    When I fill the "Username" field with "ada"
    And I fill the "you@example.com" field with "ada@example.com"
    Then the "Username" field should have the value "ada"
    And the "Email address" field should have the value "ada@example.com"

  Scenario: One of several
    Then the first list item should have the text "Item Alpha"
    And the 2nd list item in the "Results" section should have the text "Item Beta"
    And the last list item should contain "Epsilon"
    And the list in the "Results" section should have these items:
      | Item Alpha   |
      | Item Beta    |
      | Item Gamma   |
      | Item Delta   |
      | Item Epsilon |

  Scenario: States
    Then the "Disabled" button should be disabled
    And the "Viewer" radio button should be checked
    But I should not see "This is hidden content"
