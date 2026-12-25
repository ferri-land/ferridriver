Feature: Interaction

  Scenario: Follow a link
    Given I am on "/example-domain.html"
    When I click the "More information" link
    Then I should be on "/domain-info.html"

  Scenario: Drag one thing to another
    Given I am on "/input/drag-n-drop.html"
    When I drag the element "#source" to the element "#target"
    Then I should see "Dropped" in the element "#target"
